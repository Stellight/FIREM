use crate::{Fault, INVALID, STORAGE};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

pub(crate) const MISSING: Fault = (-32004, "项目不存在或已移除，请重新加载工作区");
const PATH: Fault = (-32005, "目录不可用或已重定向，请重新扫描");

// Check each segment, including parents of environment markers.
pub(crate) fn local(base: &Path, relative: &str) -> Option<PathBuf> {
    let mut path = base.to_owned();
    for part in Path::new(relative).components() {
        match part {
            std::path::Component::CurDir => continue,
            std::path::Component::Normal(name) => path.push(name),
            _ => return None,
        }
        let meta = fs::symlink_metadata(&path).ok()?;
        if meta.is_symlink() {
            return None;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return None;
            }
        }
    }
    Some(path)
}

fn read(base: &Path, file: &str) -> Option<String> {
    let path = local(base, file)?;
    if !path.is_file() {
        return None;
    }
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(262145)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() <= 262144).then_some(text)
}

fn json_field(dir: &Path, file: &str, key: &str) -> Option<String> {
    let value: Value = serde_json::from_str(&read(dir, file)?).ok()?;
    value.pointer(key)?.as_str().map(str::to_owned)
}

fn observe(dir: &Path, kind: &str) -> Value {
    let (markers, tools): (&[&str], &[&str]) = match kind {
        "Python" => (
            &[
                ".venv/pyvenv.cfg",
                "venv/pyvenv.cfg",
                ".python-version",
                "uv.lock",
                "poetry.lock",
                "requirements.txt",
                "pyproject.toml",
            ],
            &["python", "uv", "pip"],
        ),
        "JS/TS" => (
            &[
                "package.json",
                "node_modules",
                "package-lock.json",
                "pnpm-lock.yaml",
                "yarn.lock",
                ".nvmrc",
                ".node-version",
            ],
            &["node", "npm", "pnpm"],
        ),
        "C/C++" => (
            &[
                "CMakeLists.txt",
                "CMakePresets.json",
                "vcpkg.json",
                "build/CMakeCache.txt",
            ],
            &["cmake", "gcc", "cl"],
        ),
        ".NET" => (
            &[
                "global.json",
                "obj/project.assets.json",
                "packages.lock.json",
            ],
            &["dotnet"],
        ),
        "Docker" => (
            &[
                "Dockerfile",
                "compose.yaml",
                "compose.yml",
                "docker-compose.yml",
                "docker-compose.yaml",
            ],
            &["docker"],
        ),
        _ => (&[], &[]),
    };
    let files: Vec<_> = markers
        .iter()
        .filter(|m| {
            local(dir, m).is_some_and(|p| {
                if **m == "node_modules" {
                    p.is_dir()
                } else {
                    p.is_file()
                }
            })
        })
        .collect();
    let mut findings = Vec::new();
    let mut record = |source: &str, value: Option<String>| {
        if let Some(v) = value
            .filter(|v| !v.trim().is_empty() && v.len() <= 128 && !v.contains(char::is_control))
        {
            findings.push(format!("{source} · {v}"));
        }
    };
    match kind {
        "Python" => {
            for file in [".venv/pyvenv.cfg", "venv/pyvenv.cfg"] {
                if let Some(text) = read(dir, file) {
                    record(
                        file,
                        text.lines()
                            .filter_map(|l| l.split_once('='))
                            .find(|(k, _)| matches!(k.trim(), "version" | "version_info"))
                            .map(|(_, v)| format!("Python {}", v.trim())),
                    );
                }
            }
            record(
                ".python-version",
                read(dir, ".python-version").map(|s| s.trim().to_owned()),
            );
            record(
                "pyproject.toml · requires-python",
                read(dir, "pyproject.toml").and_then(|text| {
                    let config: toml::Value = toml::from_str(&text).ok()?;
                    Some(
                        config
                            .get("project")?
                            .get("requires-python")?
                            .as_str()?
                            .to_owned(),
                    )
                }),
            );
        }
        "JS/TS" => {
            record(
                "package.json · engines.node",
                json_field(dir, "package.json", "/engines/node"),
            );
            record(
                "package.json · packageManager",
                json_field(dir, "package.json", "/packageManager"),
            );
            for file in [".nvmrc", ".node-version"] {
                record(file, read(dir, file).map(|s| s.trim().to_owned()))
            }
        }
        ".NET" => record(
            "global.json · SDK",
            json_field(dir, "global.json", "/sdk/version"),
        ),
        "C/C++" => record(
            "CMakeLists.txt",
            read(dir, "CMakeLists.txt").and_then(|s| {
                s.lines()
                    .find(|l| {
                        l.trim_start()
                            .to_lowercase()
                            .starts_with("cmake_minimum_required(")
                    })
                    .map(|l| l.split('#').next().unwrap().trim().to_owned())
            }),
        ),
        "Docker" => record(
            "Dockerfile",
            read(dir, "Dockerfile").and_then(|s| {
                s.lines()
                    .find(|l| l.trim_start().to_ascii_uppercase().starts_with("FROM "))
                    .map(|l| l.trim().to_owned())
            }),
        ),
        _ => (),
    }
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for tool in tools {
        if search_path().any(|p| {
            [".exe", ".cmd", ""]
                .iter()
                .any(|ext| p.join(format!("{tool}{ext}")).is_file())
        }) {
            found.push(tool)
        } else {
            missing.push(tool)
        }
    }
    json!({"kind":kind,"files":files,"findings":findings,"found":found,"missing":missing,"verified":false})
}

pub(crate) fn search_path() -> impl Iterator<Item = PathBuf> {
    let paths = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&paths)
        .filter(|p| p.is_absolute())
        .collect::<Vec<_>>()
        .into_iter()
}

fn open_code(path: &Path) -> Result<Value, Fault> {
    let installed = [
        ("LOCALAPPDATA", "Programs/Microsoft VS Code/Code.exe"),
        ("ProgramFiles", "Microsoft VS Code/Code.exe"),
        ("ProgramFiles(x86)", "Microsoft VS Code/Code.exe"),
    ];
    let exe = installed
        .iter()
        .filter_map(|(key, suffix)| env::var_os(key).map(|dir| PathBuf::from(dir).join(suffix)))
        .chain(
            search_path()
                .filter(|p| p.join("code.cmd").is_file())
                .filter_map(|p| Some(p.parent()?.join("Code.exe"))),
        )
        .find(|p| p.is_absolute() && p.is_file())
        .ok_or((
            -32006,
            "未找到 VS Code，请检查安装目录或将其 bin 目录加入 PATH",
        ))?;
    let raw = path.to_str().ok_or(PATH)?;
    let folder = if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        raw.strip_prefix(r"\\?\").unwrap_or(raw).to_owned()
    };
    Command::new(exe)
        .arg("--new-window")
        .arg(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| (-32006, "无法启动 VS Code，请检查安装和权限"))?;
    Ok(json!({"launched":true}))
}

pub fn handle(
    db: &mut Connection,
    root: &Path,
    method: &str,
    args: &Value,
) -> Result<Value, Fault> {
    let id = args["id"].as_str().ok_or(INVALID)?;
    let key = root.to_str().ok_or(INVALID)?;
    let project: String = db
        .query_row(
            "SELECT directory FROM projects WHERE workspace=?1 AND id=?2",
            [key, id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| STORAGE)?
        .ok_or(MISSING)?;
    if matches!(
        method,
        "v1.remove" | "v1.preview" | "v1.decide" | "v1.restore"
    ) || (method == "v1.snapshot"
        && !matches!(
            args["action"].as_str(),
            Some("list" | "compare" | "reconcile")
        ))
    {
        crate::changes::snapshots::resources::require_awake(db, id)?;
    }
    match method {
        "v1.ai" => crate::ai::handle(db, root, id, args),
        "v1.snapshot" => crate::changes::snapshots::handle(db, root, id, args),
        "v1.preview" | "v1.decide" | "v1.history" | "v1.restore" => {
            crate::changes::handle(db, root, id, method, args)
        }
        "v1.dependencies" => crate::environments::cached(db, id).map_err(|_| STORAGE),
        "v1.update" => {
            let tags = validated_tags(args)?;
            let favorite = args
                .get("favorite")
                .map(|v| v.as_bool().ok_or(INVALID))
                .transpose()?;
            if tags.is_none() && favorite.is_none() {
                return Err(INVALID);
            }
            if db.execute("UPDATE projects SET tags=coalesce(?1,tags),favorite=coalesce(?2,favorite) WHERE workspace=?3 AND id=?4",params![tags,favorite,key,id]).map_err(|_|STORAGE)?==0{return Err(MISSING)}
            Ok(json!({"updated":true}))
        }
        "v1.remove" => {
            if args["confirm"] != true {
                return Err(INVALID);
            }
            let tx = db.transaction().map_err(|_| STORAGE)?;
            tx.execute("DELETE FROM components WHERE project_id=?1", [id])
                .map_err(|_| STORAGE)?;
            if tx
                .execute(
                    "DELETE FROM projects WHERE workspace=?1 AND id=?2",
                    [key, id],
                )
                .map_err(|_| STORAGE)?
                == 0
            {
                return Err(MISSING);
            }
            tx.commit().map_err(|_| STORAGE)?;
            Ok(json!({"removed":true}))
        }
        "v1.open" => {
            let relative = if let Some(value) = args.get("directory") {
                let d = value.as_str().ok_or(INVALID)?;
                db.query_row(
                    "SELECT directory FROM components WHERE project_id=?1 AND directory=?2",
                    [id, d],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|_| STORAGE)?
                .ok_or(INVALID)?
            } else {
                project
            };
            let result = open_code(&local(root, &relative).filter(|p| p.is_dir()).ok_or(PATH)?)?;
            let _ = db.execute("INSERT OR REPLACE INTO activity(project) VALUES(?)", [id]);
            Ok(result)
        }
        _ => {
            let mut stmt=db.prepare("SELECT directory,evidence FROM components WHERE project_id=?1 ORDER BY directory").map_err(|_|STORAGE)?;
            let rows = stmt
                .query_map([id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(|_| STORAGE)?;
            let mut components = vec![];
            let mut environments = vec![];
            for row in rows {
                let (directory, raw) = row.map_err(|_| STORAGE)?;
                let evidence: Value = serde_json::from_str(&raw).map_err(|_| STORAGE)?;
                let dir = local(root, &directory).filter(|p| p.is_dir());
                let mut observations = vec![];
                if let Some(path) = &dir {
                    for kind in evidence.as_object().ok_or(STORAGE)?.keys() {
                        crate::environments::probe(path, &directory, kind, &mut environments);
                        observations.push(observe(path, kind))
                    }
                }
                components.push(json!({"directory":directory,"available":dir.is_some(),"observations":observations}));
            }
            drop(stmt);
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            crate::environments::save(db, id, now, &environments).map_err(|_| STORAGE)?;
            let snapshot_warnings =
                if crate::changes::snapshots::resources::require_awake(db, id).is_ok() {
                    crate::changes::snapshots::automatic(db, root, id)
                } else {
                    vec![]
                };
            Ok(
                json!({"snapshotWarnings":snapshot_warnings,"components":components,"checkedAt":now,"environments":environments,"cached":false}),
            )
        }
    }
}

#[cfg(windows)]
pub(crate) fn identity(file: &std::fs::File) -> Option<(u32, u64, u32)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };

    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The handle remains open for the call and info is writable.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return None;
    }
    Some((
        info.dwVolumeSerialNumber,
        (info.nFileIndexHigh as u64) << 32 | info.nFileIndexLow as u64,
        info.nNumberOfLinks,
    ))
}
#[cfg(not(windows))]
pub(crate) fn identity(_: &std::fs::File) -> Option<(u32, u64, u32)> {
    None
}

pub(crate) fn validated_tags(args: &Value) -> Result<Option<String>, Fault> {
    let mut tags = None;
    if let Some(input) = args.get("tags") {
        let mut clean = Vec::new();
        for tag in input.as_array().ok_or(INVALID)? {
            let s = tag.as_str().ok_or(INVALID)?.trim();
            if s.is_empty()
                || s.chars().count() > 32
                || s.contains([',', '，'])
                || s.contains(char::is_control)
            {
                return Err((-32602, "标签需为 1 至 32 个字符，不含逗号或换行"));
            }
            if !clean.contains(&s) {
                clean.push(s)
            }
        }
        if clean.len() > 20 {
            return Err((-32602, "每个项目最多 20 个标签"));
        }
        tags = Some(json!(clean).to_string());
    }
    Ok(tags)
}
