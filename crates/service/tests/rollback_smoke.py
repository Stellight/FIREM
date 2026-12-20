"""Round trip between trusted local builds. All databases and environments are disposable."""
import argparse
from contextlib import closing
from pathlib import Path
import shutil
import sqlite3
import subprocess
import tempfile
import venv
import zipfile

import release_smoke as release


def verify_databases(data):
    for name in ("firem.sqlite", "snapshots.sqlite"):
        with closing(sqlite3.connect((data / name).as_uri() + "?mode=ro", uri=True)) as db:
            assert db.execute("PRAGMA integrity_check").fetchall() == [("ok",)], name


def exercise(base, previous):
    root = base / "工作区"
    data = base / "data"
    saved = base / "before-upgrade"
    current = base / "candidate"
    restored = base / "recovered"
    data.mkdir()
    with zipfile.ZipFile(previous) as archive:
        archive.extract("firem-service.exe", base / "previous")
    subprocess.run([release.setup, "--extract", current], timeout=30, check=True)
    prior = base / "previous" / "firem-service.exe"
    release.service = prior
    env = root / ".venv"
    venv.EnvBuilder(with_pip=False).create(env)
    source = root / "requirements.txt"
    source.write_bytes(b"demo==1.0\n")
    marker = env / "checkpoint.txt"
    marker.write_bytes(b"before")

    def rpc(method, **params):
        return release.rpc(root, data, method, **params)

    rpc("import", components=[dict(directory=".", project=".")])
    pid = rpc("list")["components"][0]["id"]
    rpc("update", id=pid, tags=["stable"], favorite=True)
    rpc("inspect", id=pid)
    slot = dict(id=pid, directory=".", scope=".venv")
    snapshot = rpc("snapshot", action="save", name="before", **slot)["snapshotId"]
    library = rpc("library")
    index = rpc("dependencies", id=pid)
    # Each RPC subprocess has exited. Keep the entire data directory, including any WAL files.
    verify_databases(data)
    shutil.copytree(data, saved)
    release.service = current / "firem-service.exe"
    assert rpc("library") == library and rpc("dependencies", id=pid) == index
    assert not rpc("snapshot", action="compare", **{"from": snapshot}, **slot)["files"]
    marker.write_bytes(b"after")
    rpc("update", id=pid, tags=["candidate"], favorite=False)
    rpc("snapshot", action="save", name="after", **slot)
    assert len(rpc("snapshot", action="list", **slot)["snapshots"]) == 2
    assert rpc("library") != library
    verify_databases(data)

    # Switch back using a fresh copy. Never open the upgraded DB with an older binary.
    upgraded = data
    data = Path(shutil.copytree(saved, restored))
    release.service = prior
    verify_databases(data)
    assert rpc("library") == library and rpc("dependencies", id=pid) == index
    assert len(rpc("snapshot", action="list", **slot)["snapshots"]) == 1
    assert marker.read_bytes() == b"after"
    plan = rpc("snapshot", action="preview", snapshotId=snapshot, **slot)
    result = rpc("snapshot", action="decide", planId=plan["planId"], approve=True, **slot)
    assert result["verified"] and marker.read_bytes() == b"before"
    assert source.read_bytes() == b"demo==1.0\n"
    for directory in saved, upgraded, restored:
        verify_databases(directory)
    print(previous.name, "->", release.version, "-> previous passed")
    print("Offline data rollback, both SQLite stores, project identity, tags, cache, snapshot restore and source preservation passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--previous", required=True, type=Path, help="Trusted prior portable ZIP")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="firem-rollback-") as directory:
        exercise(Path(directory).resolve(), args.previous)
