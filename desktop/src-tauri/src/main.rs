#![cfg_attr(windows, windows_subsystem = "windows")]

use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, WindowEvent,
};

struct Session {
    data: PathBuf,
    workspace: Mutex<Option<PathBuf>>,
    worker: std::sync::mpsc::Sender<Option<PathBuf>>,
}

fn rpc(data: &Path, root: &Path, method: &str, params: Value) -> Result<Value, String> {
    let exe = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name(format!("firem-service{}", std::env::consts::EXE_SUFFIX));
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .env_remove("FIREM_MCP_TOKEN")
        .arg(root)
        .arg(data)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("无法启动同目录的 firem-service，请检查安装文件。{e}"))?;
    let request = json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
    let sent = writeln!(child.stdin.take().unwrap(), "{request}");
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "工作区或索引不可用，请检查目录权限。{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    sent.map_err(|e| e.to_string())?;
    let mut response: Value =
        serde_json::from_slice(&output.stdout).map_err(|_| "服务返回格式错误")?;
    if let Some(message) = response["error"]["message"].as_str() {
        return Err(message.into());
    }
    if response["id"] != 1 || !response["result"].is_object() {
        return Err("服务响应无效".into());
    }
    Ok(response["result"].take())
}

#[tauri::command]
async fn workspace(app: AppHandle, action: String, params: Option<Value>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let session = app.state::<Session>();
        let mut current = session.workspace.try_lock().map_err(|_| "工作区正忙")?;
        let mut params = params.unwrap_or_else(|| json!({}));
        let picked = match action.as_str() {
            "backup" | "pickBackup" | "verify" => {
                let dialog = rfd::FileDialog::new();
                let path = match action.as_str() {
                    "backup" => dialog
                        .add_filter("FIREM", &["json"])
                        .set_file_name("FIREM-backup.json")
                        .save_file(),
                    "verify" => dialog.add_filter("FIREM", &["exe", "zip"]).pick_file(),
                    _ => dialog.add_filter("FIREM", &["json"]).pick_file(),
                };
                let Some(path) = path else {
                    return Ok(Value::Null);
                };
                if action == "pickBackup" {
                    return Ok(json!({"path":path}));
                }
                params = json!({"path":path,"op":if action=="backup"{"export"}else{"verify"}});
                None
            }
            "migration" if matches!(params["op"].as_str(), Some("preview" | "apply")) => None,
            "choose" => match rfd::FileDialog::new().set_title("选择工作区").pick_folder() {
                Some(path) => Some(path),
                None => return Ok(Value::Null),
            },
            "list" | "members" | "groups" | "scan" | "import" | "update" | "remove" | "inspect"
            | "dependencies" | "automation" | "mcp" | "ai" | "resources" | "snapshot"
            | "preview" | "decide" | "history" | "restore" | "open" => None,
            _ => return Err("不支持的操作".into()),
        };
        let Some(root) = picked.as_ref().or(current.as_ref()) else {
            return Ok(Value::Null);
        };
        let method = match action.as_str() {
            "backup" | "verify" | "migration" => "v1.maintenance",
            "scan" => "v1.scan",
            "import" => "v1.import",
            "update" => "v1.update",
            "remove" => "v1.remove",
            "inspect" => "v1.inspect",
            "dependencies" => "v1.dependencies",
            "automation" => "v1.automation",
            "mcp" => "v1.mcp",
            "ai" => "v1.ai",
            "resources" => "v1.resources",
            "snapshot" => "v1.snapshot",
            "preview" => "v1.preview",
            "decide" => "v1.decide",
            "history" => "v1.history",
            "restore" => "v1.restore",
            "open" => "v1.open",
            "members" => "v1.members",
            "groups" => "v1.groups",
            _ => "v1.library",
        };
        let mut result = rpc(&session.data, root, method, params)?;
        result["workspace"] = json!(root);
        if hosted() && action == "list" {
            if let Ok(view) = std::env::var("FIREM_INITIAL_VIEW") {
                result["initialView"] = json!(view);
            }
        }
        if picked.is_some() {
            fs::write(
                session.data.join("workspace.txt"),
                root.to_str().ok_or("路径编码无效")?,
            )
            .map_err(|_| "无法保存工作区路径")?;
            *current = picked;
        }
        if method == "v1.library" || method == "v1.automation" {
            let enabled = result["trayWorker"] == true || result["settings"]["mode"] == "tray";
            session
                .worker
                .send(if enabled { current.clone() } else { None })
                .map_err(|_| "无法连接后台任务管理器")?;
        }
        Ok(result)
    })
    .await
    .map_err(|e| e.to_string())?
}

// Closing the parent end of stdin also signals shutdown after an unexpected desktop exit.
fn supervise(data: PathBuf) -> std::sync::mpsc::Sender<Option<PathBuf>> {
    use std::sync::mpsc::{channel, RecvTimeoutError};
    let (tx, rx) = channel::<Option<PathBuf>>();
    std::thread::spawn(move || {
        let Ok(path) = std::env::current_exe() else {
            return;
        };
        let exe = path.with_file_name(format!("firem-service{}", std::env::consts::EXE_SUFFIX));
        let mut desired = None;
        let mut child: Option<std::process::Child> = None;
        loop {
            match rx.recv_timeout(std::time::Duration::from_secs(5)) {
                Ok(next) if desired != next => {
                    desired = next;
                    if let Some(mut previous) = child.take() {
                        drop(previous.stdin.take());
                        let _ = previous.wait();
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {}
            }
            if let Some(root) = &desired {
                if child
                    .as_mut()
                    .is_some_and(|p| matches!(p.try_wait(), Ok(None)))
                {
                    continue;
                }
                let mut cmd = Command::new(&exe);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(0x08000000);
                }
                child = cmd
                    .env_remove("FIREM_MCP_TOKEN")
                    .arg(root)
                    .arg(&data)
                    .arg("worker")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .ok();
            }
        }
    });
    tx
}

fn show(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

#[tauri::command]
fn memory_target(window: tauri::WebviewWindow, idle: bool) {
    // Older WebView2 runtimes may lack the memory target interface.
    #[cfg(windows)]
    {
        let _ = window.with_webview(move |view| {
            use webview2_com::Microsoft::Web::WebView2::Win32::{
                ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
            };
            use windows_core::Interface;
            // The controller and COM interface stay on the webview thread.
            unsafe {
                if let Ok(core) = view
                    .controller()
                    .CoreWebView2()
                    .and_then(|c| c.cast::<ICoreWebView2_19>())
                {
                    let _ = core.SetMemoryUsageTargetLevel(if idle {
                        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                    } else {
                        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                    });
                }
            }
        });
    }
}

fn hosted() -> bool {
    std::env::var_os("FIREM_NATIVE_HOST").is_some()
}

fn main() {
    let result = tauri::Builder::default()
        .setup(|app| {
            let portable = std::env::current_exe()?.with_file_name("portable.flag");
            let data = if portable.is_file() {
                portable.with_file_name("FIREM-Data")
            } else {
                app.path().app_local_data_dir()?
            };
            #[cfg(debug_assertions)]
            let data = std::env::var_os("FIREM_TEST_DATA")
                .map(PathBuf::from)
                .unwrap_or(data);
            fs::create_dir_all(&data)?;
            let workspace = fs::read_to_string(data.join("workspace.txt"))
                .ok()
                .map(|p| {
                    PathBuf::from(
                        p.trim_start_matches('\u{feff}')
                            .trim_end_matches(['\r', '\n']),
                    )
                })
                .filter(|p| p.is_absolute());
            app.manage(Session {
                worker: supervise(data.clone()),
                data,
                workspace: Mutex::new(workspace),
            });
            if hosted() {
                return Ok(());
            }
            let open = MenuItem::with_id(app, "open", "打开 FIREM", true, None::<&str>)?;
            let exit = MenuItem::with_id(app, "exit", "退出 FIREM", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &exit])?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("FIREM")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show(app),
                    "exit" => app.exit(0),
                    _ => (),
                })
                .on_tray_icon_event(|tray, event| {
                    if matches!(
                        event,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        }
                    ) {
                        show(tray.app_handle())
                    }
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|win, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if !hosted() && win.hide().is_ok() {
                    api.prevent_close()
                }
            }
        })
        .invoke_handler(tauri::generate_handler![workspace, memory_target])
        .run(tauri::generate_context!());
    if let Err(error) = result {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("FIREM 启动失败")
            .set_description(format!(
                "请检查 WebView2 运行时和数据目录写入权限。便携版请完整解压到可写目录。\n{error}"
            ))
            .show();
        std::process::exit(1)
    }
}
