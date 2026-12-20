use super::*;
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::{ErrorKind, Read},
};

pub(super) fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    let m = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(IO),
    };
    if m.is_symlink() || (!m.is_file() && !m.is_dir()) {
        return Err(UNSAFE);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(UNSAFE);
        }
    }
    Ok(Some(m))
}

pub fn check_directory(path: &Path) -> Result<()> {
    if metadata(path)?.is_some_and(|m| !m.is_dir()) {
        return Err(UNSAFE);
    }
    Ok(())
}

fn walk(path: &Path, dst: Option<&Path>, digest: &mut Sha256, depth: usize) -> Result<()> {
    if depth > 96 {
        return Err(UNSAFE);
    }
    let Some(meta) = metadata(path)? else {
        if depth > 0 {
            return Err(STALE);
        }
        digest.update(b"missing");
        return Ok(());
    };
    if meta.is_dir() {
        digest.update(b"dir");
        if let Some(d) = dst {
            fs::create_dir(d).map_err(|_| IO)?
        }
        let mut files = fs::read_dir(path)
            .map_err(|_| IO)?
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(|_| IO)?;
        files.sort_by_key(|e| e.file_name());
        for f in files {
            let name = f.file_name();
            let text = name.to_str().ok_or(UNSAFE)?;
            digest.update((text.len() as u64).to_le_bytes());
            digest.update(text.as_bytes());
            walk(
                &f.path(),
                dst.map(|p| p.join(&name)).as_deref(),
                digest,
                depth + 1,
            )?;
        }
        digest.update(0u64.to_le_bytes());
    } else {
        digest.update(b"file");
        digest.update(meta.len().to_le_bytes());
        let mut source = File::open(path).map_err(|_| IO)?;
        let mut sink = dst.map(File::create_new).transpose().map_err(|_| IO)?;
        let mut buf = vec![0; 65536];
        loop {
            let n = source.read(&mut buf).map_err(|_| IO)?;
            if n == 0 {
                break;
            }
            digest.update(&buf[..n]);
            if let Some(file) = &mut sink {
                use std::io::Write;
                file.write_all(&buf[..n]).map_err(|_| IO)?;
            }
        }
    }
    Ok(())
}
pub fn fingerprint(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    walk(path, None, &mut hash, 0)?;
    Ok(format!("{:x}", hash.finalize()))
}
pub fn copy(src: &Path, dst: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    walk(src, Some(dst), &mut hash, 0)?;
    Ok(format!("{:x}", hash.finalize()))
}

pub fn baseline(target: &Target, tool: Option<&Path>) -> Result<String> {
    let mut hash = Sha256::new();
    hash.update(target.path.as_os_str().as_encoded_bytes());
    hash.update(fingerprint(&target.path)?);
    let files: &[&str] = if target.kind == "Python" {
        &[
            "pyproject.toml",
            "requirements.txt",
            "uv.lock",
            "poetry.lock",
            ".python-version",
        ]
    } else {
        &[
            "package.json",
            "package-lock.json",
            "npm-shrinkwrap.json",
            ".node-version",
            ".nvmrc",
            "pnpm-lock.yaml",
            "yarn.lock",
        ]
    };
    for name in files {
        hash.update(fingerprint(&target.dir.join(name))?)
    }
    if target.kind == "Python" {
        let base = local(&target.dir, &target.scope).ok_or(UNSAFE)?;
        hash.update(fingerprint(&base.join("pyvenv.cfg"))?);
        if let Some(exe) = local(&base, "Scripts/python.exe") {
            hash.update(fingerprint(&exe)?)
        }
    }
    if let Some(exe) = tool {
        hash.update(fingerprint(exe)?);
        if target.kind == "JS/TS" {
            hash.update(fingerprint(&tools::npm(exe)?)?)
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

pub fn lock(target: &Target) -> Result<File> {
    lock_path(&target.path)
}
pub fn lock_path(path: &Path) -> Result<File> {
    let key = path.to_string_lossy().to_lowercase();
    let path =
        std::env::temp_dir().join(format!("firem-{:x}.lock", Sha256::digest(key.as_bytes())));
    exclusive(path)
}

pub(super) fn exclusive(path: PathBuf) -> Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(0);
    }
    #[cfg(not(windows))]
    {
        return Err(UNSAFE);
    }
    #[cfg(windows)]
    opts.open(path).map_err(|_| BUSY)
}

pub fn swap(src: &Path, dst: &Path, old: &Path) -> Result<()> {
    if metadata(old)?.is_some() {
        return Err(STALE);
    }
    let replacing = metadata(src)?.is_some();
    let existed = metadata(dst)?.is_some();
    if existed {
        fs::rename(dst, old).map_err(|_| IO)?
    }
    if replacing && fs::rename(src, dst).is_err() {
        if existed && fs::rename(old, dst).is_err() {
            return Err((-32107, "切换失败，请从恢复目录手动还原"));
        }
        return Err(IO);
    }
    Ok(())
}
