"""Run the Windows change cycle in temporary directories, with no network access."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile


def wheel(folder, version):
    dist = f"demopkg-{version}.dist-info"
    files = {
        "demopkg/__init__.py": f'__version__="{version}"',
        dist + "/METADATA": f"Metadata-Version: 2.1\nName: demopkg\nVersion: {version}\n",
        dist + "/WHEEL": "Wheel-Version: 1.0\nRoot-Is-Purelib: true\nTag: py3-none-any\n",
    }
    files[dist + "/RECORD"] = "".join(
        f"{name},,\n" for name in [*files, dist + "/RECORD"]
    )
    with zipfile.ZipFile(folder / f"demopkg-{version}-py3-none-any.whl", "w") as z:
        for name, data in files.items():
            z.writestr(name, data)


def smoke(base, cache):
    root = base / "开发 测试"
    data = base / "data"
    root.mkdir()
    wheels = data / "wheels"
    wheels.mkdir(parents=True)
    exe = Path(__file__).resolve().parents[3] / "target/debug/firem-service.exe"

    def rpc(method, **params):
        msg = {"jsonrpc": "2.0", "method": "v1." + method, "id": 1, "params": params}
        reply = json.loads(subprocess.check_output(
            [exe, root, data], input=json.dumps(msg).encode(), timeout=150
        ))
        assert "error" not in reply, reply
        return reply["result"]

    (root / "package.json").write_text("{}")
    (root / "requirements.txt").write_text("demopkg>=1.0")
    venv = root / ".venv"
    (venv / "Lib/site-packages").mkdir(parents=True)
    (venv / "pyvenv.cfg").write_text("version = 3.13.15")
    for version in ["1.0.0", "2.0.0"]:
        wheel(wheels, version)
    cases = [(".venv", "demopkg", "1.0.0", "2.0.0")]
    if cache:
        shutil.copytree(cache, data / "npm-cache")
        cases.append(("node_modules", "picocolors", "1.1.0", "1.1.1"))
    rpc("import", components=[{"directory": ".", "project": "."}])
    project = rpc("list")["components"][0]["id"]

    if cache:
        shutil.copytree(cache, root / ".npm")
        (root / ".npmrc").write_text("cache=./.npm")
        plan = rpc("resources", action="preview", operation="clean", id=project,
                   items=[{"directory": ".", "scope": ".npm/_cacache"}])
        rpc("resources", action="decide", planId=plan["planId"], approve=True)
        assert not (root / ".npm/_cacache").exists()
        assert (data / "npm-cache/_cacache").is_dir()
        print("Local npm cache cleanup passed")

    for scope, name, low, high in cases:
        def installed():
            envs = rpc("inspect", id=project)["environments"]
            env = next(e for e in envs if e["runtime"]["scope"] == scope)
            return env["packages"].get(name, {}).get("installed")

        for action, version in zip(
            ["install", "upgrade", "downgrade", "remove"], [low, high, low, None]
        ):
            old = installed()
            plan = rpc("preview", id=project, directory=".", scope=scope,
                       changes=[{"name": name, "version": version}], offline=True)
            assert not plan["blockers"] and plan["diff"][0]["action"] == action, plan
            assert installed() == old
            result = rpc("decide", id=project, planId=plan["planId"], approve=True,
                         includeInspection=action != "upgrade")
            assert result["status"] == "applied" and installed() == version, result
            if action == "upgrade":
                assert "inspection" not in result
            else:
                env = next(e for e in result["inspection"]["environments"]
                           if e["runtime"]["scope"] == scope)
                assert env["packages"].get(name, {}).get("installed") == version
        result = rpc("restore", id=project, planId=plan["planId"], approve=True)
        assert result["status"] == "restored" and installed() == low, result
        print(f"{scope} install, upgrade, downgrade, uninstall and restore passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--npm-cache", type=Path, help="Dedicated cache with both picocolors versions")
    with tempfile.TemporaryDirectory() as folder:
        smoke(Path(folder), parser.parse_args().npm_cache)
