//! Windows Everything SDK IPC v1. Index hits only narrow the native directory walk.
use crate::Fault;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

const MAX_RESULTS: usize = 50000;
type Hits = Result<Vec<PathBuf>, &'static str>;

pub fn scan(root: &Path, args: &Value) -> Result<Value, Fault> {
    let instance = args["instance"].as_str().unwrap_or("");
    if instance.len() > 80 || instance.contains(char::is_control) {
        return Err(crate::INVALID);
    }
    scan_with(root, args["everything"] == true, |root| {
        query(root, instance)
    })
}

fn scan_with(
    root: &Path,
    enabled: bool,
    search: impl FnOnce(&Path) -> Hits,
) -> Result<Value, Fault> {
    let mut reason = None;
    if enabled {
        match search(root) {
            Ok(paths) => {
                let candidates = branches(root, paths);
                if !candidates.is_empty() {
                    if let Ok((items, skipped)) = firem_core::scan_branches(root, &candidates) {
                        if !items.is_empty() {
                            return Ok(
                                json!({"components":items,"skipped":skipped,"source":"everything"}),
                            );
                        }
                    }
                }
                reason = Some("empty");
            }
            Err(e) => reason = Some(e),
        }
    }
    let (items, skipped) = firem_core::scan_report(root)
        .map_err(|_| (-32001, "扫描失败，请检查工作区路径和读取权限"))?;
    Ok(json!({"components":items,"skipped":skipped,"source":"native","fallback":reason}))
}

// Never open an index-supplied path. Match the ancestor set against real entries
// enumerated under the authorized root, retaining native exclusions and link checks.
fn branches(root: &Path, hits: Vec<PathBuf>) -> HashSet<PathBuf> {
    let mut dirs = HashSet::new();
    for path in hits {
        if path.components().count() > 256 {
            return HashSet::new();
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        if !rel
            .components()
            .all(|p| matches!(p, std::path::Component::Normal(_)))
        {
            continue;
        }
        let Some(parent) = path.parent() else {
            continue;
        };
        for ancestor in parent.ancestors() {
            if dirs.len() > 100000 {
                return HashSet::new();
            }
            if !ancestor.starts_with(root) || !dirs.insert(ancestor.to_owned()) || ancestor == root
            {
                break;
            }
        }
    }
    dirs
}

#[cfg(not(windows))]
fn query(_: &Path, _: &str) -> Hits {
    Err("unsupported")
}

#[cfg(windows)]
fn query(root: &Path, instance: &str) -> Hits {
    let path = root
        .to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .filter(|s| s.as_bytes().get(1) == Some(&b':'))
        .ok_or("unsupported")?;
    let pattern = format!(
        r#"file: "{}\" <ext:py;pyw;js;ts;mjs;cjs;jsx;tsx;csproj;fsproj;vbproj;sln;slnx|requirements.txt|pyproject.toml|Pipfile|package.json|pnpm-workspace.yaml|CMakeLists.txt|vcpkg.json|Dockerfile|compose.yaml|compose.yml>"#,
        path.trim_end_matches('\\')
    );
    let bytes = ipc::request(&pattern, instance)?;
    decode(&bytes)
}

#[cfg(any(windows, test))]
fn decode(data: &[u8]) -> Hits {
    let word = |i: usize| -> Result<usize, &'static str> {
        let b = data.get(i..i + 4).ok_or("invalid")?;
        Ok(u32::from_le_bytes(b.try_into().unwrap()) as usize)
    };
    let count = word(20)?;
    if count > MAX_RESULTS || count != word(8)? || word(24)? != 0 {
        return Err("limit");
    }
    let start = 28 + 12 * count;
    if start > data.len() {
        return Err("invalid");
    }
    let mut remaining = data.len() / 2;
    let mut string = |offset: usize| -> Result<String, &'static str> {
        if offset < start || offset % 2 != 0 {
            return Err("invalid");
        }
        let mut units = Vec::new();
        for pair in data
            .get(offset..)
            .ok_or("invalid")?
            .chunks_exact(2)
            .take(32768)
        {
            remaining = remaining.checked_sub(1).ok_or("invalid")?;
            let unit = u16::from_le_bytes([pair[0], pair[1]]);
            if unit == 0 {
                return String::from_utf16(&units).map_err(|_| "invalid");
            }
            units.push(unit);
        }
        Err("invalid")
    };
    let mut paths = Vec::with_capacity(count);
    for i in 0..count {
        let row = 28 + i * 12;
        let name = string(word(row + 4)?)?;
        let dir = string(word(row + 8)?)?;
        if name.is_empty() || name.contains(['\\', '/', ':']) || dir.contains('/') {
            continue;
        }
        paths.push(PathBuf::from(format!(r"\\?\{dir}\{name}")));
    }
    Ok(paths)
}

#[cfg(windows)]
mod ipc {
    use std::{
        cell::RefCell,
        ptr::{null, null_mut},
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::HWND, System::DataExchange::COPYDATASTRUCT, UI::WindowsAndMessaging::*,
    };
    const REPLY: usize = 0x46495245;
    thread_local! {static RESPONSE:RefCell<Option<Vec<u8>>>=const{RefCell::new(None)};}

    unsafe extern "system" fn receive(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
        if msg == WM_COPYDATA && l != 0 {
            // Windows owns the COPYDATA buffers only for this callback.
            let copy = &*(l as *const COPYDATASTRUCT);
            if copy.dwData == REPLY && !copy.lpData.is_null() && copy.cbData <= 16 * 1024 * 1024 {
                let data =
                    std::slice::from_raw_parts(copy.lpData.cast::<u8>(), copy.cbData as usize);
                RESPONSE.with(|slot| *slot.borrow_mut() = Some(data.to_vec()));
                return 1;
            }
            return 0;
        }
        DefWindowProcW(hwnd, msg, w, l)
    }

    pub(super) fn request(pattern: &str, instance: &str) -> Result<Vec<u8>, &'static str> {
        let class = windows_sys::w!("FIREM.Everything.Reply");
        // One owner RPC at a time, with a message-only window on the calling thread.
        unsafe {
            let mut name = String::from("EVERYTHING_TASKBAR_NOTIFICATION");
            if !instance.is_empty() {
                name.push_str(&format!("_({instance})"))
            }
            let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let target = FindWindowW(name.as_ptr(), null());
            if target.is_null() {
                return Err("unavailable");
            }
            let wc = WNDCLASSW {
                lpfnWndProc: Some(receive),
                lpszClassName: class,
                ..Default::default()
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                0,
                class,
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null(),
            );
            if hwnd.is_null() {
                return Err("unavailable");
            }
            let mut body: Vec<u8> = [hwnd as u32, REPLY as u32, 0, 0, super::MAX_RESULTS as u32]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect();
            body.extend(pattern.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
            let copy = COPYDATASTRUCT {
                dwData: 2,
                cbData: body.len() as u32,
                lpData: body.as_mut_ptr().cast(),
            };
            RESPONSE.with(|slot| slot.take());
            let start = Instant::now();
            let mut accepted = 0;
            let sent = SendMessageTimeoutW(
                target,
                WM_COPYDATA,
                hwnd as usize,
                &copy as *const _ as isize,
                SMTO_ABORTIFHUNG,
                800,
                &mut accepted,
            );
            let result = loop {
                if sent == 0 || start.elapsed() >= Duration::from_millis(1000) {
                    break Err("timeout");
                }
                if accepted == 0 {
                    break Err("unavailable");
                }
                let mut msg = MSG::default();
                if PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
                if let Some(bytes) = RESPONSE.with(|slot| slot.take()) {
                    break Ok(bytes);
                }
                std::thread::sleep(Duration::from_millis(4));
            };
            DestroyWindow(hwnd);
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn invalid_responses_are_bounded() {
        assert_eq!(decode(&[0; 8]).unwrap_err(), "invalid");
        let mut payload = [0u8; 40];
        payload[8] = 1;
        assert_eq!(decode(&payload).unwrap_err(), "limit");
        payload[20] = 1;
        assert_eq!(decode(&payload).unwrap_err(), "invalid");
        payload[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(decode(&payload).unwrap_err(), "invalid");
    }

    #[test]
    fn branches_cannot_expand_authorization_and_failures_fall_back() {
        let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let work = base.join("root");
        for path in [
            "root/repo/.git/HEAD",
            "root/repo/ui/package.json",
            "root/node_modules/x/package.json",
            "outside/package.json",
            "root/other/app.py",
        ] {
            let p = base.join(path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "{}").unwrap();
        }
        let root = work.canonicalize().unwrap();
        let native = scan_with(&root, false, |_| panic!("disabled")).unwrap();
        assert_eq!(native["components"].as_array().unwrap().len(), 2);
        for failure in ["timeout", "unavailable", "limit", "invalid"] {
            let fallback = scan_with(&root, true, |_| Err(failure)).unwrap();
            assert_eq!(fallback["components"], native["components"]);
            assert_eq!(fallback["fallback"], failure);
        }
        let fast = scan_with(&root, true, |r| {
            Ok(vec![
                r.join("../outside/package.json"),
                r.parent().unwrap().join("outside/package.json"),
                r.join("node_modules/x/package.json"),
                r.join("missing/package.json"),
                r.join("repo/ui/package.json"),
                r.join("repo/ui/package.json"),
            ])
        })
        .unwrap();
        assert_eq!(fast["source"], "everything");
        assert_eq!(fast["components"].as_array().unwrap().len(), 1);
        assert_eq!(fast["components"][0]["project"], "repo");
        assert_eq!(fast["components"][0]["directory"], "repo/ui");
        fs::remove_dir_all(base).unwrap();
    }
}

#[cfg(all(test, windows))]
#[test]
fn nonresponsive_index_has_a_deadline() {
    use std::{
        ptr::null_mut,
        sync::mpsc,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let instance = uuid::Uuid::new_v4().to_string();
    let name: Vec<_> = format!("EVERYTHING_TASKBAR_NOTIFICATION_({instance})")
        .encode_utf16()
        .chain([0])
        .collect();
    let (ready, wait) = mpsc::channel();
    let (stop, done) = mpsc::channel();
    let thread = std::thread::spawn(move || unsafe {
        // Test-only top-level window deliberately does not pump its message queue.
        let wc = WNDCLASSW {
            lpfnWndProc: Some(DefWindowProcW),
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&wc), 0);
        let window = CreateWindowExW(
            0,
            name.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!window.is_null());
        ready.send(()).unwrap();
        let _ = done.recv_timeout(Duration::from_secs(5));
        DestroyWindow(window);
        UnregisterClassW(name.as_ptr(), null_mut());
    });
    wait.recv_timeout(Duration::from_secs(3)).unwrap();
    let start = Instant::now();
    let status = ipc::request("file: test", &instance);
    let _ = stop.send(());
    thread.join().unwrap();
    assert_eq!(status.unwrap_err(), "timeout");
    assert!(start.elapsed() < Duration::from_secs(3));
}
