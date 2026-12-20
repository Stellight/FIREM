"""Run against the release service in an isolated directory. Times include process startup."""
import json
import sqlite3
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

import release_smoke as release


def exercise(base):
    root, data = base / "projects", base / "data"
    root.mkdir()
    data.mkdir()
    exe = release.repo / "target/release/firem-service.exe"
    release.service = exe
    selected = release.seed(root, data)

    def measure(method, **args):
        request = json.dumps(dict(jsonrpc="2.0", id=1, method="v1." + method, params=args)).encode()
        times = []
        for _ in range(11):
            start = time.perf_counter()
            out = subprocess.check_output([exe, root, data], input=request, timeout=15)
            times.append((time.perf_counter() - start) * 1000)
            reply = json.loads(out)
            assert "result" in reply, reply
        print(f"{method}: first {times[0]:.1f} ms, repeat median {statistics.median(times[1:]):.1f} ms, max {max(times):.1f} ms, {len(out)} bytes")
        return reply["result"]

    result = measure("dependencySearch", filter={"name": "dep-80", "installed": "1"})
    assert result["total"] == 1000 and result["nextOffset"] == 60
    result = measure("projectSearch", query="PKG-1", kind="JS/TS", favorite=False,
                     filter={"name": "dep-80", "mode": "installed"})
    assert result["total"] == 111
    for command in [["uses", "dep-80"], ["search", "pkg-1"]]:
        cli = json.loads(subprocess.check_output([exe, root, data, *command], timeout=15))
        assert cli["total"] == (1000 if command[0] == "uses" else 111)

    # One large project with runtime diagnostics to catch repeated JSON decoding per package.
    with sqlite3.connect(data / "firem.sqlite") as db:
        env, directory = db.execute("SELECT id,directory FROM environments WHERE project_id=?", (selected,)).fetchone()
        details = dict(scope="node_modules", kind="JS/TS", diagnostics=[
            dict(code="missing", name=f"pkg-{i}", spec=">=1") for i in range(5000)])
        db.execute("UPDATE environments SET details=? WHERE id=?", (json.dumps(details), env))
        db.executemany("INSERT INTO dependencies VALUES(?,?, '>=1',NULL,NULL,'missing','{}')",
                       ((env, f"pkg-{i}") for i in range(5000)))
    db.close()
    target = dict(id=selected, directory=directory, scope="node_modules")
    assert len(measure("dependencies", id=selected)["environments"][0]["packages"]) == 5100
    assert measure("environmentSummary", id=selected)["environments"][0]["differences"] == 5000
    assert measure("diagnostics", target=target, page={"offset": 4980})["nextOffset"] is None
    result = measure("dependencySearch", id=selected, filter=dict(directory=directory, scope="node_modules"))
    assert result["total"] == 5100 and len(result["items"]) == 60


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="firem-queries-") as tmp:
        exercise(Path(tmp))
