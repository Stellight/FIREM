use super::*;
use crate::management::search_path;
use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub fn npm(node: &Path) -> Result<PathBuf> {
    local(
        node.parent().ok_or(TOOL)?,
        "node_modules/npm/bin/npm-cli.js",
    )
    .filter(|p| p.is_file())
    .ok_or(TOOL)
}

pub fn find(root: &Path, py: bool) -> Result<PathBuf> {
    let exe = if py { "python.exe" } else { "node.exe" };
    let path = search_path()
        .map(|dir| dir.join(exe))
        .filter_map(|p| p.canonicalize().ok())
        .find(|p| {
            p.is_file() && !p.starts_with(root) && !p.to_string_lossy().contains("WindowsApps")
        })
        .ok_or(TOOL)?;
    if !py {
        npm(&path)?;
    }
    Ok(path)
}

fn native_path(path: &Path) -> Result<&str> {
    let s = path.to_str().ok_or(IO)?;
    Ok(s.strip_prefix(r"\\?\").unwrap_or(s))
}

fn run(mut cmd: Command, dir: &Path) -> Result<()> {
    cmd.current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for (key, _) in std::env::vars_os() {
        let upper = key.to_string_lossy().to_ascii_uppercase();
        if ["PYTHON", "PIP_", "NODE_", "NPM_", "VIRTUAL_ENV"]
            .iter()
            .any(|p| upper.starts_with(p))
        {
            cmd.env_remove(key);
        }
    }
    cmd.env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("PIP_CONFIG_FILE", "NUL")
        .env("npm_config_userconfig", "NUL")
        .env("npm_config_globalconfig", dir.join("empty.npmrc"));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut process = cmd.spawn().map_err(|_| TOOL)?;
    let start = Instant::now();
    loop {
        if let Some(status) = process.try_wait().map_err(|_| TOOL)? {
            return if status.success() { Ok(()) } else { Err(TOOL) };
        }
        if start.elapsed() > Duration::from_secs(120) {
            let _ = process.kill();
            let _ = process.wait();
            return Err((-32108, "包管理器超时，未提交临时目录"));
        }
        std::thread::sleep(Duration::from_millis(80));
    }
}

fn py_remove(stage: &Path, name: &str) -> Result<()> {
    let mut owned = vec![];
    let mut others = BTreeSet::new();
    let mut prune = BTreeSet::new();
    for entry in fs::read_dir(stage).map_err(|_| IO)? {
        let path = entry.map_err(|_| IO)?.path();
        if !path.to_string_lossy().ends_with(".dist-info") {
            continue;
        }
        let metadata = fs::read_to_string(path.join("METADATA")).map_err(|_| RECORD)?;
        let key = metadata
            .lines()
            .take_while(|s| !s.is_empty())
            .find_map(|s| s.strip_prefix("Name: "))
            .ok_or(RECORD)?
            .trim()
            .to_ascii_lowercase()
            .replace(['_', '.'], "-");
        let record = fs::read_to_string(path.join("RECORD")).map_err(|_| RECORD)?;
        for line in record.lines() {
            let rel = line.split(',').next().ok_or(RECORD)?;
            if key != name {
                others.insert(rel.to_ascii_lowercase());
                continue;
            }
            if rel.is_empty()
                || rel.contains(['"', '\\', ':'])
                || rel
                    .split('/')
                    .any(|s| s.is_empty() || s == ".." || s == "." || s.ends_with([' ', '.']))
            {
                return Err(RECORD);
            }
            let first = rel.split('/').next().unwrap();
            let module = first
                .trim_end_matches(".py")
                .to_ascii_lowercase()
                .replace('_', "-");
            if module != name && Some(first) != path.file_name().and_then(|v| v.to_str()) {
                return Err(RECORD);
            }
            owned.push(rel.to_owned());
        }
    }
    if owned.is_empty() {
        return Err(RECORD);
    }
    for rel in owned {
        if others.contains(&rel.to_ascii_lowercase()) {
            return Err(RECORD);
        }
        let path = stage.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if path.is_file() {
            fs::remove_file(&path).map_err(|_| IO)?;
            for parent in path.ancestors().skip(1).take_while(|p| *p != stage) {
                prune.insert(parent.to_owned());
            }
        }
    }
    for dir in prune.into_iter().rev() {
        let _ = fs::remove_dir(dir);
    }
    Ok(())
}

fn merge(src: &Path, dest: &Path) -> Result<()> {
    for item in fs::read_dir(src).map_err(|_| IO)? {
        let item = item.map_err(|_| IO)?;
        let to = dest.join(item.file_name());
        if item.path().is_dir() {
            if !to.exists() {
                fs::create_dir(&to).map_err(|_| IO)?
            }
            merge(&item.path(), &to)?
        } else {
            if to.exists() {
                return Err(RECORD);
            }
            files::copy(&item.path(), &to)?;
        }
    }
    Ok(())
}

pub fn prepare(plan: &Plan, stage: &Path, work: &Path, data: &Path) -> Result<()> {
    let py = plan.scope != "node_modules";
    for (change, diff) in plan.changes.iter().zip(&plan.diff) {
        let name = &change.name;
        let path = stage.join(name.replace('/', std::path::MAIN_SEPARATOR_STR));
        if diff["from"].is_string() {
            if py {
                py_remove(stage, name)?
            } else {
                if !path.is_dir() {
                    return Err(STALE);
                }
                fs::remove_dir_all(&path).map_err(|_| IO)?;
            }
        }
        let Some(version) = &change.version else {
            continue;
        };
        let tool = plan.tool.as_ref().ok_or(TOOL)?;
        let dir = work.join(Uuid::new_v4().to_string());
        fs::create_dir(&dir).map_err(|_| IO)?;
        let mut cmd = Command::new(tool);
        if py {
            let output = dir.join("wheel");
            cmd.args([
                "-I",
                "-m",
                "pip",
                "--isolated",
                "--disable-pip-version-check",
                "--no-input",
                "install",
                "--no-compile",
                "--only-binary=:all:",
                "--no-deps",
                "--no-user",
                "--target",
                native_path(&output)?,
            ]);
            if plan.offline {
                cmd.arg("--no-index");
                if let Some(wheels) = local(data, "wheels") {
                    cmd.arg("--find-links").arg(native_path(&wheels)?);
                }
            } else {
                cmd.args(["--index-url", "https://pypi.org/simple"]);
            }
            cmd.arg(format!("{name}=={version}"));
            run(cmd, &dir)?;
            files::fingerprint(&output)?;
            let mut pure = false;
            for item in fs::read_dir(&output).map_err(|_| TOOL)? {
                let path = item.map_err(|_| TOOL)?.path();
                if path.ends_with("Scripts")
                    || path.ends_with("bin")
                    || path.extension().is_some_and(|ext| ext == "pth")
                {
                    return Err(RECORD);
                }
                if path.to_string_lossy().ends_with(".dist-info") {
                    let wheel = fs::read_to_string(path.join("WHEEL")).map_err(|_| RECORD)?;
                    pure = wheel
                        .lines()
                        .any(|l| l.eq_ignore_ascii_case("Root-Is-Purelib: true"));
                }
            }
            if !pure {
                return Err(RECORD);
            }
            merge(&output, stage)?;
        } else {
            fs::write(dir.join("package.json"), "{}").map_err(|_| IO)?;
            // Keep npm's young generation small while the desktop remains resident.
            cmd.args(["--optimize-for-size", "--max-semi-space-size=1"])
                .arg(native_path(&npm(tool)?)?)
                .args([
                    "install",
                    "--prefix",
                    native_path(&dir)?,
                    "--registry=https://registry.npmjs.org/",
                    "--ignore-scripts",
                    "--no-bin-links",
                    "--no-package-lock",
                    "--no-audit",
                    "--no-fund",
                    "--install-strategy=nested",
                    "--fetch-retries=0",
                    "--no-save",
                ]);
            if plan.offline {
                cmd.arg("--offline");
            }
            cmd.arg("--cache")
                .arg(native_path(&data.join("npm-cache"))?);
            cmd.arg(format!("{name}@{version}"));
            run(cmd, &dir)?;
            let output = local(&dir, &format!("node_modules/{name}")).ok_or(TOOL)?;
            fs::create_dir_all(path.parent().ok_or(IO)?).map_err(|_| IO)?;
            files::copy(&output, &path)?;
        }
    }
    Ok(())
}
