"""Isolated Windows package, index migration and scale checks. Run after packaging."""
import json
import platform
import shutil
import sqlite3
import statistics
import subprocess
import tempfile
import time
import zipfile
from contextlib import closing
from pathlib import Path

repo = Path(__file__).resolve().parents[3]
dist = repo / "target/distribution"
version = (repo / "VERSION").read_text().strip()
prefix = "FIREM-" + version
setup = dist / (prefix + "-setup.exe")
archive = dist / (prefix + "-portable.zip")


def rpc(root, data, method="maintenance", reject=False, **params):
    req = dict(jsonrpc="2.0", id=1, method="v1." + method, params=params)
    result = subprocess.run([service, root, data], input=json.dumps(req), capture_output=True,
                            check=True, encoding="utf8", timeout=40)
    response = json.loads(result.stdout)
    assert ("error" in response) == reject, response.get("error")
    return response["error" if reject else "result"]


def check_staging_gate(stage, test_key, should_pass):
    args = ["pwsh.exe", "-NoProfile", "-File", repo / "packaging/verify-staged.ps1", "-Stage", stage]
    if test_key:
        args.append("-TestKey")
    p = subprocess.run(args, capture_output=True, timeout=60)
    if should_pass:
        assert p.returncode == 0 and b"payload parity passed" in p.stdout, p.stderr
    else:
        assert p.returncode != 0 and b"FIREM rejected staged" in p.stderr, p.stderr


def packages():
    subprocess.run([setup, "--extract", install], check=True, timeout=30)
    assert subprocess.run([setup, "--extract", install], timeout=30).returncode == 1
    with zipfile.ZipFile(archive) as z:
        assert set(z.namelist()) == {"firem-desktop.exe", "firem-service.exe",
                                    "portable.flag"}
        z.extractall(base / "portable")
        for path in install.iterdir():
            assert path.read_bytes() == z.read(path.name)
    assert not (install / "portable.flag").exists()
    for src in (archive, setup):
        result = rpc(old, data, op="verify", path=str(src))
        assert result["testKey"] is True
        assert result["relation"] == "same" and result["size"] == src.stat().st_size
        assert result["package"] == ("portable" if src == archive else "setup")
        assert result["current"] == result["version"] == version and not result["newer"]
    check_staging_gate(dist, test_key=True, should_pass=True)
    check_staging_gate(dist, test_key=False, should_pass=False)
    item = base / archive.name
    shutil.copy(archive, item)
    assert rpc(old, data, op="verify", path=str(item), reject=True)["code"] == -32810
    sig = Path(str(item) + ".sig")
    valid = Path(str(archive) + ".sig").read_bytes()
    sig.write_bytes(bytes([valid[0] ^ 1]) + valid[1:])
    assert rpc(old, data, op="verify", path=str(item), reject=True)["code"] == -32810
    sig.write_bytes(valid)
    with item.open("r+b") as f:
        f.write(b"XX")
    assert rpc(old, data, op="verify", path=str(item), reject=True)["code"] == -32811
    check_staging_gate(base, test_key=True, should_pass=False)
    print("Package extraction, collision, signatures, mode mismatch and tampering passed")


def migration():
    for fail in (True, False):
        dbdir = base / ("v8-" + str(fail))
        dbdir.mkdir()
        dbfile = dbdir / "firem.sqlite"
        with closing(sqlite3.connect(dbfile)) as db:
            for n in range(1, 9):
                db.executescript((repo / f"crates/service/src/{n:03}.sql").read_text("utf8"))
            if fail:
                db.execute("CREATE TABLE jobs(dummy)")
            db.execute("INSERT INTO projects(id,workspace,directory) VALUES('keep','old','.')")
            db.commit()
        res = subprocess.run([service, old, dbdir, "list"], capture_output=True)
        assert bool(res.returncode) == fail
        backup, = dbdir.glob("firem-v8-*.sqlite")
        for path in (dbfile, backup):
            with closing(sqlite3.connect(path)) as db:
                expected = 8 if fail or path == backup else 9
                assert db.execute("PRAGMA user_version").fetchone()[0] == expected
                assert db.execute("SELECT id FROM projects").fetchone() == ("keep",)
                assert bool(db.execute("SELECT 1 FROM sqlite_master WHERE name='automation'").fetchone()) == (expected == 9)
    print("Upgrade, backup and rollback passed")


def restore():
    for root, name in ((old, "api"), (new, "backend")):
        (root / name).mkdir()
        (root / name / "package.json").write_text("{}")
    rpc(old, data, "import", components=[dict(directory="api", project="api")])
    pid = rpc(old, data, "list")["components"][0]["id"]
    rpc(old, data, "update", id=pid, tags=["测试"], favorite=True)
    rpc(old, data, "automation", action="list")
    with closing(sqlite3.connect(data / "firem.sqlite")) as db:
        db.execute("INSERT INTO ai_settings VALUES(?,?,?,?)", (pid, "x", "secret", b"secret"))
        db.commit()
    path = base / "backup.json"
    rpc(old, data, op="export", path=str(path))
    rpc(old, data, op="export", path=str(path), reject=True)
    assert "secret" not in path.read_text("utf8") and str(old) not in path.read_text("utf8")
    corrupt = base / "duplicate.json"
    doc = json.loads(path.read_bytes())
    doc["projects"].append(dict(doc["projects"][0], id=pid.replace("-", ""), directory="other", components=["other"]))
    corrupt.write_text(json.dumps(doc))
    for operation in ("inspectBackup", "preview", "apply"):
        rpc(new, fresh, op=operation, path=str(corrupt), copy=True, reject=True)
    assert not rpc(new, fresh, "list")["components"]
    for target in ("api", "../api", "C:/temp"):
        assert rpc(new, fresh, op="preview", path=str(path), mapping={pid: target})["blocked"]
    args = dict(path=str(path), mapping={pid: "backend"}, rules=True)
    assert rpc(new, data, op="preview", **args)["blocked"]
    for dest, copy in ((fresh, False), (data, True)):
        preview = rpc(new, dest, op="preview", copy=copy, **args)
        assert not preview["blocked"] and preview["rules"] == 5
        assert preview["summary"]["copy"] == copy and preview["summary"]["conflicts"] == 0
        assert preview["summary"]["projects"] == len(preview["rows"])
        original = path.read_bytes()
        path.write_bytes(original + b" ")
        rpc(new, dest, op="apply", copy=copy, token=preview["token"], confirm=True, reject=True, **args)
        path.write_bytes(original)
        assert not rpc(new, dest, "list")["components"]
        rpc(new, dest, op="apply", copy=copy, token="expired", confirm=True, reject=True, **args)
        assert not rpc(new, dest, "list")["components"]
        rpc(new, dest, op="apply", copy=copy, token=preview["token"], confirm=True, **args)
        p, = rpc(new, dest, "list")["components"]
        assert (p["id"] != pid) == copy and p["favorite"] and p["tags"] == ["测试"]
        assert p["directory"] == "backend"
        settings = rpc(new, dest, "automation", action="list")["settings"]
        assert settings["mode"] == "manual" and not any(r["enabled"] for r in settings["rules"])
        rpc(new, dest, op="preview", reject=True, **args)
    print("Portable backup, path validation, stale approval, identity and disabled rules passed")


def seed(folder, index):
    choices = []
    for n in range(1000):
        name = f"pkg-{n}"
        (folder / name).mkdir()
        (folder / name / "package.json").write_text("{}")
        choices.append(dict(project=name, directory=name))
    start = time.perf_counter()
    assert rpc(folder, index, "import", components=choices)["imported"] == 1000
    print(f"Discover and import: {(time.perf_counter() - start) * 1000:.1f} ms")
    with closing(sqlite3.connect(index / "firem.sqlite")) as db:
        for n, (pid, name) in enumerate(db.execute("SELECT id,directory FROM projects")):
            if n == 500:
                selected = pid
            db.execute("INSERT INTO environments VALUES(?,?,?,1,'{}')", (n, pid, name))
        db.executemany("INSERT INTO dependencies VALUES(?,?,NULL,NULL,'1','ok','{}')",
                       ((n, f"dep-{i}") for n in range(1000) for i in range(100)))
        db.commit()
    return selected


def scale():
    folder = base / "scale"
    folder.mkdir()
    index = base / "bench"
    index.mkdir()

    selected = seed(folder, index)
    legacy = rpc(folder, index, "list")["components"]
    cards = rpc(folder, index, "library")["projects"]
    assert len(cards) == len(legacy) == 1000
    assert rpc(folder, index, "members", id=selected)["components"] == [c for c in legacy if c["id"] == selected]
    assert rpc(old, index, "members", id=selected)["components"] == []
    assert dict(rpc(folder, index, "groups")["groups"]) == {c["directory"]: c["project"] for c in legacy}
    for card, c in zip(cards, legacy):
        assert card["id"] == c["id"] and card["count"] == 1 and card["kinds"] == list(c["evidence"])
    sizes = [len(json.dumps(a, separators=(",", ":")).encode()) for a in (legacy, cards)]
    print(f"Legacy vs summary JSON bytes {sizes}")
    print(platform.platform(), platform.processor())
    for method, args in (("list", {}), ("dependencies", {"id": selected})):
        times = []
        for _ in range(11):
            start = time.perf_counter()
            result = rpc(folder, index, method, **args)
            times.append((time.perf_counter() - start) * 1000)
            if method == "list":
                assert len(result["components"]) == 1000
            else:
                assert len(result["environments"][0]["packages"]) == 100
        print(f"{method}: first {times[0]:.1f} ms, repeat median {statistics.median(times[1:]):.1f} ms, max {max(times[1:]):.1f} ms")


    config = rpc(folder, index, "automation", action="list")
    settings = config["settings"]
    settings["mode"] = "tray"
    settings["rules"] = [r for r in settings["rules"] if r["trigger"] == "change"]
    rpc(folder, index, "automation", action="save", settings=settings, revision=config["revision"])
    with subprocess.Popen([service, folder, index, "worker"], stdin=subprocess.PIPE) as worker:
        try:
            for _ in range(100):
                state = rpc(folder, index, "automation", action="list")
                if state["status"]["watching"] and not state["pending"]:
                    break
                time.sleep(.1)
            else:
                raise AssertionError("Watcher not ready")
            probe = """
            $p = Get-Process -Id PID_VALUE
            $cpu = $p.TotalProcessorTime.TotalSeconds
            $watch = [Diagnostics.Stopwatch]::StartNew()
            Start-Sleep -Seconds 10
            $p.Refresh()
            $usage = 100 * ($p.TotalProcessorTime.TotalSeconds - $cpu) / $watch.Elapsed.TotalSeconds
            '10s idle CPU (single core) {0:F2}%, final working set {1:F1} MiB' -f $usage, ($p.WorkingSet64 / 1MB)
            """
            subprocess.run(["pwsh.exe", "-NoProfile", "-Command", probe.replace("PID_VALUE", str(worker.pid))],
                           timeout=20, check=True)
        finally:
            worker.stdin.close()
            try:
                worker.wait(timeout=8)
            except subprocess.TimeoutExpired:
                worker.kill()
                raise
        assert worker.returncode == 0

if __name__ == "__main__":
    import sys
    if len(sys.argv) == 3 and sys.argv[1] == "--seed-ui":
        base = Path(sys.argv[2]).resolve()
        service = base / "portable/firem-service.exe"
        seed(base / "work", base / "portable/FIREM-Data")
        sys.exit(0)
    with tempfile.TemporaryDirectory(prefix="firem-release-") as tmp:
        base = Path(tmp)
        install = base / "install"
        service = install / "firem-service.exe"
        old, new, data, fresh = [base / s for s in ("old", "new", "data", "fresh")]
        for p in (old, new, data, fresh):
            p.mkdir()
        packages()
        migration()
        restore()
        scale()
