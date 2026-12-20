use super::*;
use notify::{RecursiveMode, Watcher};
use rusqlite::OpenFlags;
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::Read,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Instant,
};

pub(super) fn lock(db: &Connection, ws: &str) -> Result<File> {
    let path = Path::new(db.path().ok_or(STORAGE)?)
        .with_file_name(format!("worker-{:x}.lock", Sha256::digest(ws.as_bytes())));
    let mut options = OpenOptions::new();
    options.create(true).truncate(false).read(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    #[cfg(not(windows))]
    return Err(BUSY);
    #[cfg(windows)]
    options.open(path).map_err(|_| BUSY)
}

pub fn tray(root: &Path, data: &Path) -> Result<()> {
    let stop = Arc::new(AtomicBool::new(false));
    let signal = stop.clone();
    std::thread::spawn(move || {
        let _ = std::io::stdin().lock().read(&mut [0u8; 1]);
        signal.store(true, Ordering::Release);
    });
    let prepared = prepare(root, data, "tray")?;
    run(root, prepared, "tray", stop)
}

pub(super) fn prepare(root: &Path, data: &Path, mode: &str) -> Result<(Connection, File)> {
    std::fs::read_dir(root).map_err(|_| PATH)?;
    let ws = key(root)?;
    let db =
        Connection::open_with_flags(data.join("firem.sqlite"), OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|_| STORAGE)?;
    db.busy_timeout(Duration::from_secs(5))
        .map_err(|_| STORAGE)?;
    if db
        .pragma_query_value(None, "user_version", |r| r.get::<_, i32>(0))
        .map_err(|_| STORAGE)?
        != 9
    {
        return Err(STORAGE);
    }
    db.execute_batch("PRAGMA foreign_keys=ON")
        .map_err(|_| STORAGE)?;
    let _guard = lock(&db, ws)?;
    if read(&db, ws)?.1.mode != mode {
        return Err(STALE);
    }
    // Verify a writable index without claiming jobs or changing the current mode.
    db.execute_batch(
        "BEGIN IMMEDIATE; UPDATE automation SET heartbeat=heartbeat WHERE 0; ROLLBACK;",
    )
    .map_err(|_| STORAGE)?;
    Ok((db, _guard))
}
pub(super) fn run(
    root: &Path,
    prepared: (Connection, File),
    mode: &str,
    stop: Arc<AtomicBool>,
) -> Result<()> {
    let ws = key(root)?;
    let (db, _guard) = prepared;
    recover(&db, ws)?;
    let outcome = listen(&db, root, mode, stop);
    let warning = outcome.as_ref().err().map(|e| e.1);
    db.execute(
        "UPDATE automation SET worker=NULL,heartbeat=NULL,watching=0,warning=? WHERE workspace=?",
        params![warning, ws],
    )
    .map_err(|_| STORAGE)?;
    outcome
}

pub(super) fn recover(db: &Connection, ws: &str) -> Result<()> {
    db.execute("UPDATE jobs SET state='interrupted',note='工作进程中断，请核对后重试',finished=unixepoch() WHERE workspace=? AND state='running'",[ws]).map_err(|_|STORAGE)?;
    Ok(())
}

fn schedule(
    db: &Connection,
    ws: &str,
    mode: &str,
    startup: bool,
    dirty: Option<&HashSet<String>>,
    rescan: bool,
) -> Result<()> {
    let tx = transaction(db)?;
    let (_, config) = read(&tx, ws)?;
    if config.mode != mode {
        return Ok(());
    }
    for r in config.rules.iter().filter(|r| r.enabled) {
        match r.trigger.as_str() {
            "startup" if startup => jobs::enqueue(&tx, ws, r, "startup", None)?,
            "change" if rescan => jobs::enqueue(&tx, ws, r, "reconcile", None)?,
            "change" if dirty.is_some() => jobs::enqueue(&tx, ws, r, "change", dirty)?,
            "timer" => {
                let changed=tx.execute("UPDATE schedules SET due=unixepoch()+? WHERE workspace=? AND rule=? AND due<=unixepoch()",params![r.minutes*60,ws,r.id]).map_err(|_|STORAGE)?;
                if changed > 0 {
                    jobs::enqueue(&tx, ws, r, "timer", None)?
                }
            }
            _ => {}
        }
    }
    tx.commit().map_err(|_| STORAGE)
}

fn listen(db: &Connection, root: &Path, mode: &str, stop: Arc<AtomicBool>) -> Result<()> {
    let ws = key(root)?;
    let (sender, receiver) = mpsc::sync_channel::<notify::Event>(2048);
    let overflow = Arc::new(AtomicBool::new(false));
    let mut watcher = None;
    let mut pending = HashSet::new();
    let mut rescan = false;
    let mut first = None;
    let mut last = Instant::now();
    let mut retry = last;
    let mut tick = last;
    let mut heartbeat = last;
    let mut startup = true;
    let mut revision = String::new();
    let mut debounce = Duration::from_millis(600);
    let mut queued = false;
    while !stop.load(Ordering::Acquire) {
        let time = Instant::now();
        if time >= tick {
            let (rev, settings) = read(db, ws)?;
            if settings.mode != mode {
                break;
            }
            let changed = revision != rev;
            revision = rev;
            debounce = Duration::from_millis(settings.debounce);
            let watch = settings
                .rules
                .iter()
                .any(|r| r.enabled && r.trigger == "change");
            if !watch {
                watcher = None;
                pending.clear();
                first = None;
                rescan = false;
                retry = time;
            }
            if watch && watcher.is_none() && time >= retry {
                let tx = sender.clone();
                let flag = overflow.clone();
                watcher =
                    notify::recommended_watcher(move |value: notify::Result<notify::Event>| {
                        match value {
                            Ok(event) if !event.kind.is_access() && !event.need_rescan() => {
                                if tx.try_send(event).is_err() {
                                    flag.store(true, Ordering::Release)
                                }
                            }
                            Ok(event) if event.kind.is_access() => {}
                            _ => flag.store(true, Ordering::Release),
                        }
                    })
                    .and_then(|mut w| {
                        w.watch(root, RecursiveMode::Recursive)?;
                        Ok(w)
                    })
                    .ok();
                if !startup || watcher.is_none() {
                    rescan = true;
                    first = Some(time)
                }
                retry = time + Duration::from_secs(60);
            }
            if time >= heartbeat || changed {
                let warning = if watch && watcher.is_none() {
                    Some("监听不可用，每分钟重试并核对索引")
                } else {
                    None
                };
                db.execute("UPDATE automation SET worker=?,heartbeat=unixepoch(),watching=?,warning=? WHERE workspace=?",params![mode,watcher.is_some(),warning,ws]).map_err(|_|STORAGE)?;
                db.execute(
                    "DELETE FROM jobs WHERE workspace=? AND finished<unixepoch()-7776000",
                    [ws],
                )
                .map_err(|_| STORAGE)?;
                heartbeat = time + Duration::from_secs(5);
            }
            let due: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM schedules WHERE workspace=? AND due<=unixepoch())",
                    [ws],
                    |r| r.get(0),
                )
                .map_err(|_| STORAGE)?;
            if startup || due {
                schedule(db, ws, mode, startup, None, false)?
            }
            startup = false;
            queued = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM jobs WHERE workspace=? AND state='queued')",
                    [ws],
                    |r| r.get(0),
                )
                .map_err(|_| STORAGE)?;
            tick = time + Duration::from_secs(1);
        }
        if overflow.swap(false, Ordering::AcqRel) {
            rescan = true;
            first.get_or_insert(time);
        }
        if first.is_some_and(|t| {
            time.duration_since(last) >= debounce || time.duration_since(t) >= debounce * 4
        }) {
            let dirty = resolve(db, ws, &pending)?;
            if rescan || !dirty.is_empty() {
                schedule(db, ws, mode, false, Some(&dirty), rescan)?;
                queued = true
            }
            first = None;
            rescan = false;
            pending.clear();
        }
        if queued {
            queued = jobs::step(db, root, mode)?
        }
        let mut wait = if queued {
            Duration::ZERO
        } else {
            tick.saturating_duration_since(Instant::now())
        };
        if first.is_some() {
            wait = wait.min(debounce.saturating_sub(last.elapsed()))
        }
        if let Ok(event) = receiver.recv_timeout(wait) {
            // Directory metadata updates can be emitted by the indexer itself.
            let metadata_only = matches!(
                event.kind,
                notify::EventKind::Modify(notify::event::ModifyKind::Any)
            );
            for path in event.paths {
                if let Some(p) = interesting(root, &path) {
                    if metadata_only && path.is_dir() {
                        continue;
                    }
                    if pending.len() >= 4096 {
                        rescan = true
                    } else {
                        pending.insert(p);
                    }
                    last = Instant::now();
                    first.get_or_insert(last);
                }
            }
        }
    }
    Ok(())
}

fn interesting(root: &Path, p: &Path) -> Option<PathBuf> {
    let relative = p.strip_prefix(root).ok()?;
    let mut parts = relative
        .iter()
        .map(|v| v.to_string_lossy().to_ascii_lowercase())
        .collect::<Vec<_>>();
    let name = parts.pop()?;
    if parts.iter().any(|s| ignored(s)) || ignored(&name) {
        return None;
    }
    if let Some(index) = parts
        .iter()
        .position(|s| matches!(s.as_str(), ".venv" | "venv" | "node_modules"))
    {
        if matches!(
            name.as_str(),
            "package.json"
                | "pyvenv.cfg"
                | "metadata"
                | "site-packages"
                | "lib"
                | "scripts"
                | "python.exe"
        ) || name.ends_with(".dist-info")
            || parts.len() == index + 1
            || parts
                .last()
                .is_some_and(|s| s.starts_with('@') || s == "node_modules" || s == ".pnpm")
        {
            return Some(parts[..index].iter().collect());
        }
        return None;
    }
    if jobs::is_script(&name)
        || matches!(
            name.as_str(),
            "pyproject.toml"
                | "requirements.txt"
                | "pipfile"
                | "pipfile.lock"
                | "uv.lock"
                | "poetry.lock"
                | ".python-version"
                | "package.json"
                | "package-lock.json"
                | "npm-shrinkwrap.json"
                | "pnpm-workspace.yaml"
                | "pnpm-lock.yaml"
                | "yarn.lock"
                | ".nvmrc"
                | ".node-version"
                | "cmakelists.txt"
                | "vcpkg.json"
                | "dockerfile"
                | "compose.yaml"
                | "compose.yml"
                | "docker-compose.yaml"
                | "docker-compose.yml"
                | ".venv"
                | "venv"
                | "node_modules"
        )
        || [".csproj", ".fsproj", ".vbproj", ".sln", ".slnx"]
            .iter()
            .any(|ext| name.ends_with(ext))
    {
        return Some(parts.iter().collect());
    }
    None
}
fn ignored(s: &str) -> bool {
    s.starts_with(".firem-")
        || matches!(
            s,
            ".git"
                | ".tools"
                | ".hg"
                | ".svn"
                | "target"
                | "dist"
                | "build"
                | "__pycache__"
                | ".cache"
                | ".next"
                | "obj"
        )
}
fn resolve(db: &Connection, ws: &str, paths: &HashSet<PathBuf>) -> Result<HashSet<String>> {
    let mut dirty = HashSet::new();
    if paths.is_empty() {
        return Ok(dirty);
    }
    let mut stmt=db.prepare("SELECT c.directory,c.project_id FROM components c JOIN projects p ON p.id=c.project_id WHERE workspace=?").map_err(|_|STORAGE)?;
    let mut rows = stmt.query([ws]).map_err(|_| STORAGE)?;
    let mut active = HashSet::new();
    while let Some(row) = rows.next().map_err(|_| STORAGE)? {
        let dir: String = row.get(0).map_err(|_| STORAGE)?;
        let rel = if dir == "." {
            PathBuf::new()
        } else {
            PathBuf::from(dir.to_ascii_lowercase())
        };
        if paths.iter().any(|p| p.starts_with(&rel)) {
            active.insert(row.get::<_, String>(1).map_err(|_| STORAGE)?);
        }
        if paths.contains(&rel) {
            dirty.insert(dir);
        }
    }
    drop(rows);
    for id in active {
        db.execute("INSERT OR REPLACE INTO activity(project) VALUES(?)", [id])
            .map_err(|_| STORAGE)?;
    }
    Ok(dirty)
}
