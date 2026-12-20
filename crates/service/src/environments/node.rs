use super::*;
use crate::management::search_path;

#[cfg(windows)]
fn file_version(path: &Path) -> Option<String> {
    use std::{os::windows::ffi::OsStrExt, ptr};
    use windows_sys::Win32::Storage::FileSystem::*;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // Read the executable's fixed version resource without loading it as code.
    unsafe {
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), ptr::null_mut());
        if size == 0 || size > 4 * 1024 * 1024 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(wide.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let mut value = ptr::null_mut();
        let mut length = 0;
        if VerQueryValueW(
            data.as_ptr().cast(),
            [92u16, 0].as_ptr(),
            &mut value,
            &mut length,
        ) == 0
            || value.is_null()
            || (length as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let info = ptr::read_unaligned(value.cast::<VS_FIXEDFILEINFO>());
        if info.dwSignature != 0xfeef04bd {
            return None;
        }
        Some(format!(
            "{}.{}.{}",
            info.dwFileVersionMS >> 16,
            info.dwFileVersionMS & 65535,
            info.dwFileVersionLS >> 16
        ))
    }
}
#[cfg(not(windows))]
fn file_version(_: &Path) -> Option<String> {
    None
}

fn document(dir: &Path, file: &str) -> Option<Value> {
    let data = text(dir, file)?;
    if file.ends_with(".yaml") {
        serde_yaml_ng::from_str(&data).ok()
    } else {
        serde_json::from_str(&data).ok()
    }
}

fn lock(pkgs: &mut Packages, key: &str, version: &str, file: &str) {
    if node_semver::Version::parse(version).is_err() {
        return;
    }
    let p = pkgs.entry(key.into()).or_default();
    if p.locked.as_deref().is_some_and(|v| v != version) {
        p.uncertain = true
    }
    p.sources.insert(file.into());
    p.locked = Some(version.into());
}

fn locks(dir: &Path, packages: &mut Packages, notes: &mut Vec<String>) {
    for file in ["package-lock.json", "pnpm-lock.yaml"] {
        if local(dir, file).is_none() {
            continue;
        }
        let Some(doc) = document(dir, file) else {
            notes.push(format!("{file} 无法解析或超过 8 MiB"));
            continue;
        };
        if file.ends_with("json") {
            if let Some(entries) = doc["packages"].as_object() {
                for (key, entry) in entries {
                    if let (Some(name), Some(v)) =
                        (key.strip_prefix("node_modules/"), entry["version"].as_str())
                    {
                        lock(packages, name, v, file);
                    }
                }
            } else if let Some(entries) = doc["dependencies"].as_object() {
                for (key, entry) in entries {
                    if let Some(v) = entry["version"].as_str() {
                        lock(packages, key, v, file)
                    }
                }
            } else {
                notes.push("无法识别 npm 锁文件结构".into())
            }
        } else {
            let importer = if doc["importers"].is_object() {
                &doc["importers"]["."]
            } else {
                &doc
            };
            for section in ["dependencies", "devDependencies", "optionalDependencies"] {
                if let Some(deps) = importer[section].as_object() {
                    for (key, record) in deps {
                        if let Some(v) = record["version"].as_str().or_else(|| record.as_str()) {
                            lock(packages, key, v.split('(').next().unwrap(), file)
                        }
                    }
                }
            }
            notes.push("pnpm 锁定版本仅覆盖当前目录的直接依赖".into());
        }
    }
}

fn names(base: &Path) -> Option<Vec<String>> {
    let mut out = vec![];
    for name in entries(base)? {
        if name.starts_with('.') {
            continue;
        }
        if name.starts_with('@') {
            let scope = local(base, &name)?;
            for child in entries(&scope)? {
                out.push(format!("{name}/{child}"))
            }
        } else {
            out.push(name)
        }
    }
    Some(out)
}

fn package_target(base: &Path, store: Option<&Path>, relative: &str) -> Option<std::path::PathBuf> {
    if let Some(target) = local(base, relative) {
        return Some(target);
    }
    // Never read package metadata through links escaping the local pnpm store.
    let allowed = store?;
    let real = base
        .join(relative.replace('/', std::path::MAIN_SEPARATOR_STR))
        .canonicalize()
        .ok()?;
    real.starts_with(allowed).then_some(real)
}

fn valid_name(s: &str) -> bool {
    !s.contains([':', '\\'])
        && s.split('/').all(|v| !v.is_empty() && !v.starts_with('.'))
        && (!s.contains('/') || (s.starts_with('@') && s.matches('/').count() == 1))
}

fn installed(dir: &Path, packages: &mut Packages) -> bool {
    use std::collections::VecDeque;
    let Some(base) = local(dir, "node_modules") else {
        return false;
    };
    let Some(keys) = names(&base) else {
        return false;
    };
    let store = local(&base, ".pnpm").and_then(|p| p.canonicalize().ok());
    let mut complete = true;
    let mut pending = VecDeque::new();
    let mut seen = BTreeMap::new();
    for key in keys {
        let Some(target) = package_target(&base, store.as_deref(), &key) else {
            complete = false;
            continue;
        };
        if !target.is_dir() {
            continue;
        }
        seen.insert(target.clone(), key.clone());
        pending.push_back((key.clone(), key, target));
    }
    while let Some((key, path, target)) = pending.pop_front() {
        let Some(manifest) = document(&target, "package.json") else {
            complete = false;
            continue;
        };
        let Some(v) = manifest["version"].as_str() else {
            complete = false;
            continue;
        };
        let p = packages.entry(key.clone()).or_default();
        p.installed = Some(v.into());
        p.sources
            .insert(format!("node_modules/{path}/package.json"));
        if node_semver::Version::parse(v).is_err() {
            p.uncertain = true;
            complete = false
        }
        let Some(deps) = manifest["dependencies"].as_object() else {
            continue;
        };
        for child in deps.keys().filter(|s| valid_name(s)) {
            let spec = deps[child].as_str().unwrap_or("unknown").to_owned();
            // Search the nearest installed node_modules, including pnpm's sibling links.
            let mut resolved = None;
            for ancestor in target
                .ancestors()
                .take_while(|a| a.starts_with(&base) && *a != base)
            {
                if ancestor.ends_with("node_modules") {
                    continue;
                }
                let Ok(rel) = ancestor.strip_prefix(&base) else {
                    continue;
                };
                let candidate = format!(
                    "{}/node_modules/{child}",
                    rel.to_string_lossy().replace('\\', "/")
                );
                if base
                    .join(candidate.replace('/', std::path::MAIN_SEPARATOR_STR))
                    .symlink_metadata()
                    .is_err()
                {
                    continue;
                }
                resolved = package_target(&base, store.as_deref(), &candidate)
                    .map(|dest| (candidate, dest));
                if resolved.is_none() {
                    complete = false
                }
                break;
            }
            if let Some((candidate, dest)) = resolved {
                if let Some(known) = seen.get(&dest) {
                    p.requires.push((known.clone(), spec));
                    continue;
                }
                if seen.len() >= 20000 {
                    complete = false;
                    continue;
                }
                let nested = if store.as_ref().is_some_and(|s| dest.starts_with(s)) {
                    format!("{key}/node_modules/{child}")
                } else {
                    candidate.clone()
                };
                seen.insert(dest.clone(), nested.clone());
                p.requires.push((nested.clone(), spec));
                pending.push_back((nested, candidate, dest))
            } else {
                p.requires.push((child.clone(), spec))
            }
        }
    }
    complete
}

pub fn probe(dir: &Path, relative: &str) -> Environment {
    let exe = search_path()
        .map(|p| p.join(if cfg!(windows) { "node.exe" } else { "node" }))
        .find(|p| p.is_file());
    let version = exe.as_deref().and_then(file_version);
    let mut notes = vec![];
    if version.is_none() {
        notes.push("PATH 中未找到 Node.js 或无法读取文件版本".into())
    }
    let manifest = document(dir, "package.json").unwrap_or(Value::Null);
    if !manifest.is_object() {
        notes.push("package.json 不存在或无法解析".into())
    }
    let requirement = manifest["engines"]["node"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| {
            for file in [".nvmrc", ".node-version"] {
                if let Some(value) = text(dir, file) {
                    let version = value.trim().trim_start_matches('v');
                    if version.len() <= 32
                        && version.starts_with(|c: char| c.is_ascii_digit())
                        && version.chars().all(|c| c.is_ascii_digit() || c == '.')
                    {
                        notes.push(format!("Node.js 版本要求来自 {file}"));
                        return Some(version.to_owned());
                    }
                }
            }
            None
        });
    let mut packages = Packages::new();
    for section in [
        "dependencies",
        "devDependencies",
        "optionalDependencies",
        "peerDependencies",
    ] {
        if let Some(deps) = manifest[section].as_object() {
            for (name, spec) in deps {
                let p = packages.entry(name.clone()).or_default();
                p.sources.insert(format!("package.json · {section}"));
                if p.declared.is_none() {
                    let v = spec.as_str().unwrap_or("");
                    if v.contains([':', '/', '\\', '@']) || v.is_empty() {
                        p.declared = Some("非版本来源".into());
                        p.uncertain = true
                    } else {
                        p.declared = Some(v.into())
                    }
                }
                if p.declared.as_deref() != spec.as_str() {
                    p.uncertain = true
                }
                if section == "optionalDependencies" || section == "peerDependencies" {
                    p.uncertain = true
                }
            }
        }
    }
    locks(dir, &mut packages, &mut notes);
    let complete = installed(dir, &mut packages);
    if !complete {
        notes.push("node_modules 缺失、链接越界或部分包元数据不可读".into())
    }
    Runtime {
        kind: "JS/TS",
        scope: "node_modules".into(),
        version,
        requirement,
        executable: exe.map(|p| p.display().to_string()),
        notes,
    }
    .finish(relative, packages, complete)
}
