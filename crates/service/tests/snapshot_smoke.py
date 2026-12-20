"""Windows smoke test for rebuilding a real, disposable venv entirely offline."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def main(base):
    service = Path(__file__).resolve().parents[3] / "target/debug/firem-service.exe"
    root, data = base / "临时 工作区", base / "data"
    root.mkdir()
    data.mkdir()
    env = root / ".venv"
    (root / "requirements.txt").write_text("pip>=20")
    subprocess.run([sys.executable, "-m", "venv", env], check=True)

    def rpc(method, **params):
        payload = {"id": 1, "jsonrpc": "2.0", "method": "v1." + method, "params": params}
        reply = json.loads(subprocess.check_output(
            [service, root, data], input=json.dumps(payload).encode(), timeout=180
        ))
        assert "error" not in reply, reply
        return reply["result"]

    rpc("import", components=[{"directory": ".", "project": "."}])
    project = rpc("list")["components"][0]["id"]

    def snapshot(action, **params):
        return rpc("snapshot", action=action, id=project, directory=".", scope=".venv", **params)

    python = env / "Scripts" / "python.exe"
    pip_version = [python, "-I", "-m", "pip", "--version"]
    expected = subprocess.check_output(pip_version)
    key = snapshot("save", name="原始环境")["snapshotId"]
    summary = snapshot("list")["snapshots"][0]["summary"]
    assert summary["fileCount"] and summary["packageCount"]
    assert env.resolve() == base / "临时 工作区" / ".venv"
    shutil.rmtree(env)
    preview = snapshot("preview", snapshotId=key)
    assert not preview["diff"]["from"]["present"]
    restored = snapshot("decide", planId=preview["planId"], approve=True)
    assert restored["verified"]
    assert not snapshot("compare", **{"from": key})["files"]
    assert subprocess.check_output(pip_version) == expected
    for operation in ("sleep", "wake"):
        plan = rpc("resources", action="preview", id=project, operation=operation)
        result = rpc("resources", action="decide", planId=plan["planId"], approve=True)
        assert result["verified"] and env.exists() == (operation == "wake")
    assert subprocess.check_output(pip_version) == expected
    print("Restored and verified", summary["fileCount"], "files, including working pip")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        main(Path(folder).resolve())
