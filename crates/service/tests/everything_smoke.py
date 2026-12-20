"""Windows IPC test. Run only with an explicitly supplied trusted Everything 1.4 executable."""
import argparse
import ctypes as ct
from ctypes import wintypes as wt
import json
from pathlib import Path
import statistics
import subprocess
import tempfile
import time
import uuid

repo = Path(__file__).resolve().parents[3]
user = ct.WinDLL("user32")
user.FindWindowExW.argtypes = [wt.HWND, wt.HWND, wt.LPCWSTR, wt.LPCWSTR]
user.FindWindowExW.restype = wt.HWND
user.GetClassNameW.argtypes = [wt.HWND, wt.LPWSTR, ct.c_int]
user.GetWindowThreadProcessId.argtypes = [wt.HWND, ct.POINTER(wt.DWORD)]


def instance_window(pid):
    hwnd = None
    while True:
        hwnd = user.FindWindowExW(None, hwnd, None, None)
        if not hwnd:
            return None
        owner = wt.DWORD()
        user.GetWindowThreadProcessId(hwnd, ct.byref(owner))
        if owner.value == pid:
            name = ct.create_unicode_buffer(256)
            user.GetClassNameW(hwnd, name, len(name))
            if "TASKBAR_NOTIFICATION" in name.value:
                return name.value


def test(temp, exe, service, scale):
    work = temp / "测试 workspace"
    data = temp / "data"
    data.mkdir()
    for path in ["app/.git/HEAD", "app/web/package.json", "app/api/pyproject.toml",
                 "app/api/sub/nested.py", "app/忽略/node_modules/x/package.json",
                 "app/.venv/pyproject.toml", "ignored/pyvenv.cfg", "ignored/site/a.py",
                 "lib/hello.ts", "lib/hello.js", "docker/compose.yml", "cm/CMakeLists.txt",
                 "net/app.csproj", "pnpm/pnpm-workspace.yaml", "old/Dockerfile"]:
        file = work / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text("{}")
    if scale:
        for n in range(1000):
            project = work / f"project-{n:04}"
            (project / "assets" / "images").mkdir(parents=True)
            (project / "assets" / "images" / "sample.txt").write_text("data")
            (project / "package.json").write_text("{}")
    count = 1008 if scale else 8
    name = "Firem" + uuid.uuid4().hex
    ini = temp / "isolated.ini"
    escaped = str(work).replace("\\", "\\\\")
    ini.write_text("[Everything]\napp_data=0\nrun_as_admin=0\nshow_tray_icon=0\n"
                   "auto_include_fixed_volumes=0\nauto_include_removable_volumes=0\n"
                   "auto_include_fixed_refs_volumes=0\nauto_include_removable_refs_volumes=0\n"
                   f'folders="{escaped}"\nfolder_monitor_changes=0\n', encoding="utf-8-sig")
    proc = subprocess.Popen([exe, "-instance", name, "-config", ini, "-db", temp / "test.db",
                             "-startup"], cwd=temp,
                            startupinfo=subprocess.STARTUPINFO(dwFlags=subprocess.STARTF_USESHOWWINDOW, wShowWindow=0))
    try:
        for _ in range(60):
            if instance_window(proc.pid):
                break
            time.sleep(.1)
        assert instance_window(proc.pid) == f"EVERYTHING_TASKBAR_NOTIFICATION_({name})"
        time.sleep(1)
        def scan(**params):
            msg = dict(id=1, jsonrpc="2.0", method="v1.scan", params=params)
            raw = subprocess.check_output([service, work, data], input=json.dumps(msg).encode(), timeout=8)
            return json.loads(raw)["result"]
        start = time.perf_counter()
        native = scan()
        print(f"Native {(time.perf_counter()-start)*1000:.1f} ms")
        start = time.perf_counter()
        fast = scan(everything=True, instance=name)
        print(f'IPC {fast.get("source")}, fallback {fast.get("fallback")}, {(time.perf_counter()-start)*1000:.1f} ms')
        assert fast["source"] == "everything"
        assert fast["components"] == native["components"], len(fast["components"])
        print("Native parity", len(native["components"]))
        assert len(native["components"]) == count
        if scale:
            timings = {"native": [], "everything": []}
            for n in range(6):
                for backend in (["native", "everything"] if n % 2 else ["everything", "native"]):
                    begin = time.perf_counter()
                    result = scan(everything=backend == "everything", instance=name)
                    timings[backend].append((time.perf_counter() - begin) * 1000)
                    assert result["source"] == backend and result["components"] == native["components"]
            for backend, values in timings.items():
                print(f"{backend} median {statistics.median(values):.1f} ms, max {max(values):.1f} ms")
        missing = scan(everything=True, instance="Absent" + name)
        assert missing["fallback"] == "unavailable" and missing["components"] == native["components"]
        (work / "old/Dockerfile").unlink()
        refreshed = scan(everything=True, instance=name)
        assert refreshed["components"] == scan()["components"] and len(refreshed["components"]) == count - 1
        print("Missing instance and deleted file passed")
    finally:
        if proc.poll() is None:
            if instance_window(proc.pid):
                subprocess.run([exe, "-instance", name, "-quit"], cwd=temp, timeout=4)
                time.sleep(.4)
            if proc.poll() is None:
                proc.terminate()
            proc.wait(timeout=5)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--scale", action="store_true")
    parser.add_argument("everything", type=Path)
    parser.add_argument("--service", type=Path, default=repo / "target/debug/firem-service.exe")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="firem-index-") as d:
        test(Path(d).resolve(), args.everything.resolve(), args.service.resolve(), args.scale)
