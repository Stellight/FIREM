"""Read-only acceptance probe for an existing FIREM LocalService VM fixture."""
import argparse
from contextlib import closing
from pathlib import Path
import sqlite3
import subprocess
import time


def local_service_pid():
    check = r"""
    $ErrorActionPreference = 'Stop'
    $s = Get-CimInstance Win32_Service -Filter "Name='FIREM'"
    if (!$s -or $s.State -ne 'Running' -or !$s.ProcessId) {throw 'FIREM service is not running'}
    $p = Get-CimInstance Win32_Process -Filter "ProcessId=$($s.ProcessId)"
    $owner = Invoke-CimMethod -InputObject $p -MethodName GetOwnerSid
    if ($p.Name -ne 'firem-service.exe' -or $owner.ReturnValue -ne 0 -or $owner.Sid -ne 'S-1-5-19') {
        throw 'Cannot verify FIREM process under LocalService'
    }
    $s.ProcessId
    """
    return int(subprocess.check_output(["pwsh.exe", "-NoProfile", "-Command", check], timeout=15))


def heartbeat(db, workspace):
    row = db.execute("""
        SELECT heartbeat FROM automation WHERE workspace=? AND worker='service'
        AND json_extract(settings,'$.mode')='service' AND watching=1
        AND heartbeat BETWEEN unixepoch()-15 AND unixepoch()
    """, (workspace,)).fetchone()
    if row is None:
        raise RuntimeError("Expected live service heartbeat and enabled file watcher")
    return row[0]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("workspace", type=Path)
    parser.add_argument("data", type=Path)
    args = parser.parse_args()
    import os
    import nt
    root = os.path.realpath(args.workspace, strict=True)
    root = nt._getfinalpathname(root)
    pid = local_service_pid()
    with closing(sqlite3.connect((args.data.resolve() / "firem.sqlite").as_uri() + "?mode=ro", uri=True)) as db:
        first = heartbeat(db, root)
        time.sleep(7)
        if heartbeat(db, root) <= first or local_service_pid() != pid:
            raise RuntimeError("Service restarted or heartbeat stalled")
    print("LocalService identity, stable PID, file watcher and advancing heartbeat verified")
