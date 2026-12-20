"""Seed durable crash states in an isolated database. Never touch user environments."""
from contextlib import closing
from pathlib import Path
import sqlite3
import venv
import tempfile

import release_smoke as release


def exercise(base):
    release.service = release.repo / "target/release/firem-service.exe"
    root, data = base / "work", base / "data"
    env = root / ".venv"
    env.mkdir(parents=True)
    data.mkdir()
    (root / "requirements.txt").write_text("sample")
    venv.EnvBuilder(with_pip=False).create(env)
    marker = env / "preserve"
    marker.write_text("original")
    def rpc(method, **args):
        return release.rpc(root, data, method, **args)

    rpc("import", components=[{"directory": ".", "project": "."}])
    project = rpc("list")["components"][0]["id"]
    slot = dict(id=project, directory=".", scope=".venv")
    key = rpc("snapshot", action="save", name="checkpoint", **slot)["snapshotId"]
    marker.write_text("preserve me")
    for kind, table in (("snapshot", "snapshot_plans"), ("resources", "resource_plans")):
        args = dict(**slot, snapshotId=key) if kind == "snapshot" else dict(id=project, operation="sleep")
        token = rpc(kind, action="preview", **args)["planId"]
        check = dict(id=project, planId=token, action="reconcile", confirm=True)
        rpc(kind, **check, reject=True)
        with closing(sqlite3.connect(data / "firem.sqlite")) as db:
            db.execute(f"UPDATE {table} SET status='applying' WHERE id=?", (token,))
            if kind == "snapshot":
                db.execute("UPDATE snapshot_plans SET checkpoint=? WHERE id=?", (key, token))
            db.commit()
        with (data / f"operation-{project}.lock").open("a+b"):
            assert rpc(kind, **check, reject=True)["code"] == -32102
        rpc(kind, **dict(check, confirm=False), reject=True)
        result = rpc(kind, **check)
        assert result == dict(planId=token, status="interrupted")
        rpc(kind, **check, reject=True)
        rpc(kind, action="decide", planId=token, approve=True, reject=True, **slot)
        entry, = rpc("activity", id=project, kind=kind, status="interrupted")["items"]
        assert entry["planId"] == token and marker.read_text() == "preserve me"
        if kind == "snapshot":
            assert entry["checkpoint"] == key
    preview = rpc("snapshot", action="preview", snapshotId=key, **slot)
    rpc("snapshot", action="decide", approve=True, planId=preview["planId"], **slot)
    assert marker.read_text() == "original"
    print("Live lock, interrupted snapshot and sleep, replay denial and fresh recovery passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as path:
        exercise(Path(path).resolve())
