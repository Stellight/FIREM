"""Windows worker lifecycle and real filesystem events, using disposable projects only."""
import json
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time


def test(base):
    service = Path(__file__).resolve().parents[3] / "target/debug/firem-service.exe"
    work, data = base / "临时 work", base / "data"
    data.mkdir()
    (work / ".git").mkdir(parents=True)
    for name in ("api", "ui"):
        folder = work / name
        folder.mkdir(parents=True)
        (folder / "package.json").write_text('{"dependencies":{"demo":"1.0.0"}}')
        pkg = folder / "node_modules/demo"
        pkg.mkdir(parents=True)
        (pkg / "package.json").write_text('{"name":"demo","version":"1.0.0"}')
    cmd = [service, work, data]

    def rpc(method, **args):
        msg = {"jsonrpc": "2.0", "id": 1, "method": "v1." + method, "params": args}
        result = json.loads(subprocess.check_output(cmd, input=json.dumps(msg).encode(), timeout=20))
        assert "result" in result, result
        return result["result"]

    def auto(action="list", **kw):
        return rpc("automation", action=action, **kw)

    def until(predicate):
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            state = auto()
            if predicate(state):
                return state
            time.sleep(0.12)
        raise AssertionError(state)

    def worker():
        return subprocess.Popen([*cmd, "worker"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE)

    rpc("import", components=[{"directory": n, "project": "."} for n in ("api", "ui")])
    initial = auto()
    settings = initial["settings"]
    assert settings["mode"] == "manual"
    settings.update(mode="tray", debounce=400)
    saved = auto("save", revision=initial["revision"], settings=settings)
    proc = worker()
    db = sqlite3.connect(data / "firem.sqlite")
    try:
        until(lambda s: s["status"]["watching"] and not s["pending"] and len(s["jobs"]) == 2)
        health = rpc("automation", action="status")
        assert health["state"] == "online" and health["mode"] == "tray" and health["watching"], health
        assert health["nextDue"] and health["running"] == 0
        other = worker()
        assert other.wait(timeout=5) != 0
        other.stdin.close()
        old = dict(db.execute("select directory,id from environments"))
        assert set(old) == {"api", "ui"}
        manifest = work / "api/package.json"
        started = time.monotonic()
        for _ in range(12):
            manifest.write_text('{"dependencies":{"demo":"2.0.0"}}')
        state = until(lambda s: len(s["jobs"]) > 2 and not s["pending"])
        print(f"Two components, 12 writes to indexed result incl. polling {(time.monotonic() - started):.2f}s")
        assert len(state["jobs"]) == 3 and state["jobs"][0]["directory"] == "api", state
        assert db.execute("select count(*) from dependencies where status='mismatch'").fetchone()[0] == 1
        current = dict(db.execute("select directory,id from environments"))
        assert old["ui"] == current["ui"]
        manifest.write_text(manifest.read_text())
        same = until(lambda s: len(s["jobs"]) == 4 and not s["pending"])
        assert "无变化" in same["jobs"][0]["note"]
        dep = work / "api/node_modules/demo/package.json"
        dep.write_text('{"name":"demo","version":"2.0.0"}')
        until(lambda s: len(s["jobs"]) == 5 and not s["pending"])
        assert db.execute("select count(*) from dependencies where status='mismatch'").fetchone()[0] == 0
        print("Real watcher, duplicate coalescing, installed metadata and component isolation passed")
        timer = next(r for r in settings["rules"] if r["action"] == "diagnose")
        db.execute("update schedules set due=unixepoch()-100 where rule=?", (timer["id"],))
        db.commit()
        timed = until(lambda s: any(j["trigger"] == "timer" for j in s["jobs"]) and not s["pending"])
        assert sum(j["trigger"] == "timer" for j in timed["jobs"]) == 2
        assert timed["due"][timer["id"]] > time.time()
        py = work / "scripts"
        py.mkdir()
        requirements = py / "requirements.txt"
        requirements.write_text("demo==1.0")
        rpc("import", components=[{"directory": "scripts", "project": "."}])
        until(lambda s: any(j["trigger"] == "import" and j["state"] == "done" for j in s["jobs"]))
        assert db.execute("select count(*) from environments where directory='scripts'").fetchone()[0] == 1
        requirements.write_text("demo==2.0")
        until(lambda s: any(j["trigger"] == "change" and j["directory"] == "scripts" and j["state"] == "done" for j in s["jobs"]))
        assert db.execute("select count(*) from dependencies where declared='==2.0'").fetchone()[0] == 1
        print("Import while running and Python manifest refresh passed")
        proc.kill()
        proc.wait(timeout=10)
        proc.stdin.close()
        db.execute("update jobs set state='running' where id=(select max(id) from jobs)")
        db.commit()
        proc = worker()
        state = until(lambda s: any(j["state"] == "interrupted" for j in s["jobs"]) and not s["pending"])
        job = next(j for j in state["jobs"] if j["state"] == "interrupted")
        auto("retry", revision=state["revision"], jobId=job["id"], ruleId=job["rule"])
        until(lambda s: any(j["trigger"] == "retry" and j["state"] == "done" for j in s["jobs"]))
        watch = next(r for r in settings["rules"] if r["trigger"] == "change")
        watch["enabled"] = False
        saved = auto("save", revision=saved["revision"], settings=settings)
        until(lambda s: not s["status"]["watching"])
        requirements.write_text("demo==3.0")
        time.sleep(1.2)
        assert db.execute("select count(*) from dependencies where declared='==2.0'").fetchone()[0] == 1
        proc.stdin.close()
        assert proc.wait(timeout=10) == 0
        assert not auto()["status"]["online"]
        proc = worker()
        until(lambda s: s["status"]["online"] and not s["pending"])
        settings["mode"] = "manual"
        auto("save", revision=saved["revision"], settings=settings)
        assert proc.wait(timeout=10) == 0, proc.stderr.read()
        assert not auto()["status"]["online"]
        print("Singleton, overdue schedule, restart, retry, parent shutdown and mode switch passed")
    finally:
        db.close()
        proc.stdin.close()
        proc.wait(timeout=15)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        test(Path(folder).resolve())
