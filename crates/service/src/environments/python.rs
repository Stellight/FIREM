use super::*;

fn normalize(name: &str) -> String {
    name.split(['-', '_', '.'])
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase()
}

fn requirement(s: &str) -> Option<(&str, &str)> {
    let s = s.split('#').next()?.trim();
    if !s.starts_with(|c: char| c.is_ascii_alphanumeric()) || s.contains(['@', '/', ':']) {
        return None;
    }
    let end = s
        .find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_' | '.'))
        .unwrap_or(s.len());
    let mut rest = s[end..].trim();
    if rest.starts_with('[') {
        rest = rest.split_once(']')?.1.trim()
    }
    Some((&s[..end], rest))
}

fn declare(pkgs: &mut Packages, line: &str, file: &str) -> bool {
    if line.trim().is_empty() || line.trim().starts_with('#') {
        return true;
    }
    let Some((name, spec)) = requirement(line) else {
        return false;
    };
    let p = pkgs.entry(normalize(name)).or_default();
    p.sources.insert(file.into());
    let spec = if spec.is_empty() { "*" } else { spec };
    if spec.contains(';') || (spec != "*" && spec.parse::<pep440_rs::VersionSpecifiers>().is_err())
    {
        p.uncertain = true;
        p.declared = Some("条件或复杂约束".into());
        return false;
    }
    if let Some(old) = &p.declared {
        if old != spec && spec != "*" && old != "*" {
            p.declared = Some(format!("{old},{spec}"));
            return true;
        }
        if spec == "*" {
            return true;
        }
    }
    p.declared = Some(spec.into());
    true
}

fn declarations(dir: &Path, notes: &mut Vec<String>) -> (Packages, Option<String>) {
    let mut packages = Packages::new();
    let mut simple = true;
    if let Some(data) = text(dir, "requirements.txt") {
        for line in data.lines() {
            simple &= declare(&mut packages, line, "requirements.txt")
        }
    } else if local(dir, "requirements.txt").is_some() {
        notes.push("requirements.txt 无法读取或过大".into())
    }
    let mut requirement = None;
    for file in ["pyproject.toml", "uv.lock", "poetry.lock"] {
        if local(dir, file).is_none() {
            continue;
        }
        let Some(doc) = text(dir, file).and_then(|s| s.parse::<toml::Table>().ok()) else {
            notes.push(format!("{file} 无法读取或解析"));
            continue;
        };
        if file == "pyproject.toml" {
            if let Some(project) = doc.get("project") {
                requirement = project
                    .get("requires-python")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned);
                if let Some(deps) = project.get("dependencies").and_then(|v| v.as_array()) {
                    for dep in deps.iter().filter_map(|d| d.as_str()) {
                        simple &= declare(&mut packages, dep, file)
                    }
                }
            }
        } else if let Some(list) = doc.get("package").and_then(|v| v.as_array()) {
            for dep in list {
                if dep
                    .get("source")
                    .is_some_and(|s| s.get("editable").is_some() || s.get("virtual").is_some())
                {
                    continue;
                }
                if let (Some(name), Some(version)) = (
                    dep.get("name").and_then(|v| v.as_str()),
                    dep.get("version").and_then(|v| v.as_str()),
                ) {
                    let p = packages.entry(normalize(name)).or_default();
                    if p.locked.as_deref().is_some_and(|v| v != version) {
                        p.uncertain = true;
                        simple = false
                    }
                    p.locked = Some(version.into());
                    p.sources.insert(file.into());
                }
            }
        }
    }
    if !simple {
        notes.push("复杂声明、条件依赖或多版本锁定未解析，相关结果未验证".into())
    }
    if requirement.is_none() {
        if let Some(file) = text(dir, ".python-version") {
            let v = file.trim();
            if v.parse::<pep440_rs::Version>().is_ok() {
                notes.push("Python 版本要求来自 .python-version".into());
                requirement = Some(if v.split('.').count() < 3 {
                    format!("=={v}.*")
                } else {
                    format!("=={v}")
                })
            }
        }
    }
    (packages, requirement)
}

fn installed(base: &Path, folder: &str, packages: &mut Packages) -> bool {
    let Some(names) = local(base, folder).and_then(|path| entries(&path)) else {
        return false;
    };
    let mut complete = true;
    for name in names {
        if name.ends_with(".egg-info") {
            complete = false;
            continue;
        }
        if !name.ends_with(".dist-info") {
            continue;
        }
        let file = format!("{folder}/{name}/METADATA");
        let Some(raw) = text(base, &file) else {
            complete = false;
            continue;
        };
        let mut package = None;
        let mut version = None;
        let mut deps = vec![];
        for line in raw.lines().take_while(|l| !l.is_empty()) {
            if let Some((k, v)) = line.split_once(':') {
                match k.to_ascii_lowercase().as_str() {
                    "name" => package = Some(normalize(v.trim())),
                    "version" => version = Some(v.trim().to_owned()),
                    "requires-dist" if !v.contains(';') => {
                        if let Some((name, spec)) = requirement(v) {
                            let spec = spec.trim_matches(['(', ')']);
                            deps.push((
                                normalize(name),
                                if spec.is_empty() {
                                    "*".into()
                                } else {
                                    spec.into()
                                },
                            ))
                        }
                    }
                    _ => (),
                }
            }
        }
        if let (Some(key), Some(v)) = (package, version) {
            let p = packages.entry(key).or_default();
            if p.installed.is_some() || v.parse::<pep440_rs::Version>().is_err() {
                p.uncertain = true;
                complete = false
            }
            p.installed = Some(v);
            p.sources.insert(file);
            p.requires = deps;
        } else {
            complete = false
        }
    }
    complete
}

pub fn probe(dir: &Path, relative: &str) -> Vec<Environment> {
    let mut warnings = vec![];
    let (declared, requirement) = declarations(dir, &mut warnings);
    let mut result = vec![];
    for scope in [".venv", "venv"] {
        let Some(base) = local(dir, scope) else {
            continue;
        };
        let Some(cfg) = text(&base, "pyvenv.cfg") else {
            continue;
        };
        let get = |key: &str| {
            cfg.lines()
                .filter_map(|l| l.split_once('='))
                .find(|(k, _)| k.trim() == key)
                .map(|(_, v)| v.trim())
        };
        let version = get("version")
            .or_else(|| get("version_info"))
            .map(|v| v.split('.').take(3).collect::<Vec<_>>().join("."));
        let executable = ["Scripts/python.exe", "bin/python"]
            .iter()
            .filter_map(|p| local(&base, p))
            .find(|p| p.is_file())
            .map(|p| p.display().to_string());
        let mut notes = warnings.clone();
        if executable.is_none() {
            notes.push("未找到可直接读取的解释器文件，版本仅来自 pyvenv.cfg".into())
        }
        let mut packages = declared.clone();
        let folder = if local(&base, "Lib/site-packages").is_some() {
            "Lib/site-packages".into()
        } else {
            let minor = version
                .as_deref()
                .unwrap_or("")
                .split('.')
                .take(2)
                .collect::<Vec<_>>()
                .join(".");
            format!("lib/python{minor}/site-packages")
        };
        let mut complete = installed(&base, &folder, &mut packages);
        if !complete {
            notes.push("site-packages 不存在或部分元数据无法读取".into())
        }
        if get("include-system-site-packages").is_some_and(|s| s.eq_ignore_ascii_case("true")) {
            complete = false;
            notes.push("允许使用系统包，未读取全局安装目录".into());
        }
        let runtime = Runtime {
            kind: "Python",
            scope: scope.into(),
            version,
            requirement: requirement.clone(),
            executable,
            notes,
        };
        result.push(runtime.finish(relative, packages, complete))
    }
    if result.is_empty() {
        warnings.push("未找到 .venv 或 venv 的 pyvenv.cfg，未检查全局包".into());
        result.push(
            Runtime {
                kind: "Python",
                scope: "未发现虚拟环境".into(),
                version: None,
                requirement,
                executable: None,
                notes: warnings,
            }
            .finish(relative, declared, false),
        )
    }
    result
}
