"""Windows release acceptance, always in disposable directories."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path
from threading import Barrier
import json
import os
import sqlite3
import subprocess
import tempfile
import zipfile

import release_smoke as release


def preflight(root, data, expected):
    p = subprocess.run([release.service, root, data, "service-check"], capture_output=True, timeout=12)
    assert p.returncode == 2, (p.stdout, p.stderr)
    state = json.loads(p.stdout)
    assert state["identity"]["serviceLogon"] is False, state
    assert not state["identityAllowed"] and not state["ready"], state
    assert state["environmentIssue"] == expected, state


def permissions(folder, root):
    data = folder / "service-data"
    data.mkdir()
    db = data / "firem.sqlite"
    preflight(root, data, "index")
    assert not db.exists()
    state = release.rpc(root, data, "automation", action="list")
    state["settings"]["mode"] = "service"
    release.rpc(root, data, "automation", action="save", revision=state["revision"], settings=state["settings"])
    preflight(root, data, None)
    writable = db.stat().st_mode
    try:
        db.chmod(0o444)
        preflight(root, data, "index")
    finally:
        db.chmod(writable)
    lock, = data.glob("worker-*.lock")
    probe = r"""
    $ErrorActionPreference = 'Stop'
    $exe,$root,$data,$lock = $args
    function Test-FiremIssue($expected) {
        $result = & $exe $root $data service-check | ConvertFrom-Json
        if ($LASTEXITCODE -ne 2 -or $result.environmentIssue -ne $expected -or $result.ready) {
            throw "Bad preflight for $expected"
        }
    }
    $handle = [IO.File]::Open($lock,'Open','ReadWrite','None')
    try { Test-FiremIssue 'lock' } finally { $handle.Dispose() }
    $original = Get-Acl -LiteralPath $root
    $acl = Get-Acl -LiteralPath $root
    $acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new(
        [Security.Principal.WindowsIdentity]::GetCurrent().User,'ListDirectory','Deny'))
    try {
        Set-Acl -LiteralPath $root -AclObject $acl
        Test-FiremIssue 'workspace'
    } finally { Set-Acl -LiteralPath $root -AclObject $original }
    """
    subprocess.run(["pwsh.exe", "-NoProfile", "-CommandWithArgs", probe, release.service,
                    root, data, lock], check=True, timeout=30)
    preflight(root, data, None)
    print("Service preflight rejected interactive token, missing/read-only DB, competing lock and denied enumeration")


def startup(folder, root):
    def launch(_):
        barrier.wait(timeout=10)
        result = subprocess.run([release.service, root, data, "list"], capture_output=True, timeout=15)
        assert result.returncode == 0, result.stderr
        assert json.loads(result.stdout)["components"] == []

    for n in range(8):
        data = folder / str(n)
        data.mkdir()
        dbfile = data / "firem.sqlite"
        if n % 2:
            with closing(sqlite3.connect(dbfile)) as db:
                for version in range(1, 9):
                    db.executescript((release.repo / f"crates/service/src/{version:03}.sql").read_text("utf8"))
        barrier = Barrier(12)
        with ThreadPoolExecutor(12) as pool:
            list(pool.map(launch, range(12)))
        backups = list(data.glob("firem-v8-*.sqlite"))
        assert len(backups) == n % 2
        with closing(sqlite3.connect(dbfile)) as db:
            assert db.execute("PRAGMA integrity_check").fetchone() == ("ok",)
            assert db.execute("PRAGMA user_version").fetchone() == (9,)
    print("96 simultaneous-start requests in 8 batches, single migration backup and integrity passed")


def invalid_data(folder, root):
    for name in ("future", "damaged"):
        data = folder / name
        data.mkdir()
        dbfile = data / "firem.sqlite"
        if name == "future":
            with closing(sqlite3.connect(dbfile)) as db:
                db.execute("PRAGMA user_version=99")
        else:
            dbfile.write_bytes(b"broken data" * 100)
        original = dbfile.read_bytes()
        proc = subprocess.run([release.service, root, data, "list"], capture_output=True, timeout=10)
        assert proc.returncode and dbfile.read_bytes() == original
    msg = b'bad input\n{"jsonrpc":"2.0","id":2,"method":"v1.list"}\n'
    replies = subprocess.check_output([release.service, root, folder], input=msg, timeout=10)
    error, ok = map(json.loads, replies.splitlines())
    assert error["error"]["code"] == -32700 and ok["id"] == 2 and "result" in ok
    print("Damaged or newer database preserved, protocol recovered after malformed input")


def missing_runtimes(folder):
    # Only this child loses PATH. Do not rename or uninstall real toolchains.
    root, data = folder / "工作区 #1 [x] & 100% 🚀", folder / "数据 [RC] #1"
    data.mkdir()
    relative = "/".join(["deep-project"] * 20 + ["客户端"])
    project = root / relative
    (project / ".venv").mkdir(parents=True)
    (project / ".venv/pyvenv.cfg").write_text("version = 3.12.1\ninclude-system-site-packages = true")
    (project / "requirements.txt").write_text("demo==1.0.0")
    (project / "package.json").write_text('{"dependencies":{"demo":"1.0.0"}}')
    assert len(str(project)) > 260
    files = list(project.rglob("*"))
    original = {path: path.read_bytes() for path in files if path.is_file()}

    def call(method, **params):
        request = dict(jsonrpc="2.0", id=1, method="v1." + method, params=params)
        response = subprocess.check_output(
            [release.service, root, data], env={**os.environ, "PATH": str(folder / "empty")},
            input=json.dumps(request).encode(), timeout=20)
        reply = json.loads(response)
        assert "result" in reply, reply
        return reply["result"]

    call("import", components=[dict(project=relative, directory=relative)])
    pid = call("list")["components"][0]["id"]
    records = call("inspect", id=pid)["environments"]
    runtimes = {item["runtime"]["scope"]: item["runtime"] for item in records}
    assert set(runtimes) == {".venv", "node_modules"}, runtimes
    for runtime in runtimes.values():
        assert not runtime.get("executable") and not runtime["complete"] and runtime["notes"], runtime
    assert runtimes[".venv"]["version"] == "3.12.1" and not runtimes["node_modules"].get("version")
    assert set(project.rglob("*")) == set(files) and all(p.read_bytes() == b for p, b in original.items())
    print("Missing runtimes, incomplete indexes and untouched Unicode component path over 260 characters passed")


def upgrade(folder, root, previous):
    data = folder / "升级 索引"
    data.mkdir()
    old_service = folder / "old" / "firem-service.exe"
    with zipfile.ZipFile(previous) as archive:
        archive.extract("firem-service.exe", old_service.parent)
    current = release.service
    release.service = old_service
    name = "客户端 🚀"
    (root / name).mkdir()
    (root / name / "package.json").write_text('{"dependencies":{"demo":"^1.0.0"}}')
    rpc = release.rpc
    try:
        rpc(root, data, "import", components=[dict(directory=name, project=name)])
        pid = rpc(root, data, "list")["components"][0]["id"]
        rpc(root, data, "update", id=pid, tags=["迁移"], favorite=True)
        rpc(root, data, "inspect", id=pid)
        old = rpc(root, data, "list")
        deps = rpc(root, data, "dependencies", id=pid)
        auto = rpc(root, data, "automation", action="list")
    finally:
        release.service = current
    assert rpc(root, data, "list") == old
    assert rpc(root, data, "dependencies", id=pid) == deps
    state = rpc(root, data, "automation", action="list")
    assert state["settings"] == auto["settings"] and state["revision"] == auto["revision"]
    for mode in ("service", "tray", "manual"):
        settings = state["settings"]
        settings["mode"] = mode
        state = rpc(root, data, "automation", action="save", revision=state["revision"], settings=settings)
        assert state["settings"]["mode"] == mode
        preflight(root, data, None if mode == "service" else "mode")
        if mode == "service":
            result = subprocess.run([current, root, data, "worker"], input=b"", capture_output=True, timeout=10)
            assert result.returncode != 0
    print("Previous version index, UUID, cache, tags, settings and service mode exclusion passed")


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser()
    parser.add_argument("--previous", type=Path, action="append", default=[],
                        help="Trusted prior portable ZIP from a local build (repeatable)")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="FIREM 验收 ") as t:
        folder = Path(t).resolve()
        root = folder / "work"
        root.mkdir()
        install = folder / "测试 安装"
        subprocess.run([release.setup, "--test-install", install], check=True, timeout=30)
        link = install / f"FIREM {release.version}.lnk"
        assert link.is_file()
        check = '$s=(New-Object -ComObject WScript.Shell).CreateShortcut($args[0]); Write-Output $s.TargetPath $s.WorkingDirectory; if ($s.TargetPath -ne $args[1] -or $s.WorkingDirectory -ne $args[2]) { exit 1 }'
        subprocess.run(["pwsh.exe", "-NoProfile", "-CommandWithArgs", check, link,
                        install / "firem-desktop.exe", install], check=True, timeout=15)
        release.service = install / "firem-service.exe"
        permissions(folder, root)
        startup(folder, root)
        invalid_data(folder, root)
        missing_runtimes(folder)
        for i, previous in enumerate(args.previous):
            print("Testing upgrade from", previous.name)
            case = folder / f"migration-{i}"
            workspace = case / "work"
            workspace.mkdir(parents=True)
            upgrade(case, workspace, previous)
        if not args.previous:
            print("SKIP: previous version archive not supplied")
