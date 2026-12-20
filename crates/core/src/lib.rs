use serde::Serialize;
use std::{collections::BTreeMap, fs, io, path::Path};
use std::{collections::HashSet, path::PathBuf};

#[derive(Serialize)]
pub struct Component {
    pub directory: String,
    pub project: String,
    pub evidence: BTreeMap<&'static str, Vec<String>>,
}

fn manifest(name: &str) -> Option<&'static str> {
    match name {
        "requirements.txt" | "pyproject.toml" | "setup.py" | "pipfile" => Some("Python"),
        "package.json" | "pnpm-workspace.yaml" => Some("JS/TS"),
        "cmakelists.txt" | "vcpkg.json" => Some("C/C++"),
        "dockerfile"
        | "compose.yaml"
        | "compose.yml"
        | "docker-compose.yaml"
        | "docker-compose.yml" => Some("Docker"),
        n if [".csproj", ".fsproj", ".vbproj", ".sln", ".slnx"]
            .iter()
            .any(|ext| n.ends_with(ext)) =>
        {
            Some(".NET")
        }
        _ => None,
    }
}

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

pub fn scan(root: &Path) -> io::Result<Vec<Component>> {
    scan_report(root).map(|(items, _)| items)
}
pub fn scan_report(root: &Path) -> io::Result<(Vec<Component>, usize)> {
    let mut skipped = 0;
    let items = discover(root, true, &mut skipped, None)?;
    Ok((items, skipped))
}
pub fn component(dir: &Path) -> io::Result<Option<Component>> {
    Ok(discover(dir, false, &mut 0, None)?.pop())
}
pub fn scan_branches(
    root: &Path,
    branches: &HashSet<PathBuf>,
) -> io::Result<(Vec<Component>, usize)> {
    let mut skipped = 0;
    let items = discover(root, true, &mut skipped, Some(branches))?;
    Ok((items, skipped))
}
fn discover(
    root: &Path,
    recursive: bool,
    skipped: &mut usize,
    branches: Option<&HashSet<PathBuf>>,
) -> io::Result<Vec<Component>> {
    let mut pending = vec![(root.to_path_buf(), None::<String>, false)];
    let mut output = Vec::new();
    'walk: while let Some((dir, parent, inside_component)) = pending.pop() {
        let rel = dir
            .strip_prefix(root)
            .unwrap()
            .to_str()
            .ok_or(io::ErrorKind::InvalidData)?
            .replace(std::path::MAIN_SEPARATOR, "/");
        let directory = if rel.is_empty() { ".".to_owned() } else { rel };
        let mut evidence = BTreeMap::<_, Vec<String>>::new();
        let mut scripts = BTreeMap::new();
        let mut children = Vec::new();
        let mut repo = false;
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e)
                if dir != root
                    && matches!(
                        e.kind(),
                        io::ErrorKind::PermissionDenied | io::ErrorKind::NotFound
                    ) =>
            {
                *skipped += 1;
                continue;
            }
            Err(e) => return Err(e),
        };
        for entry in entries {
            let entry = entry?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| io::ErrorKind::InvalidData)?;
            let lower = name.to_ascii_lowercase();
            let meta = entry.metadata()?;
            if linked(&meta) {
                continue;
            }
            if lower == ".git" {
                repo = true;
                continue;
            }
            if meta.is_dir() {
                if recursive
                    && !lower.starts_with(".firem-")
                    && !matches!(
                        lower.as_str(),
                        "node_modules"
                            | ".venv"
                            | "venv"
                            | "__pycache__"
                            | ".tox"
                            | ".git"
                            | ".hg"
                            | ".svn"
                            | "build"
                            | "dist"
                            | "target"
                            | "bin"
                            | "obj"
                            | ".next"
                            | ".tools"
                            | ".pnpm-store"
                    )
                {
                    let path = entry.path();
                    if branches.is_none_or(|dirs| dirs.contains(&path)) {
                        children.push(path);
                    }
                }
            } else if meta.is_file() {
                if lower == "pyvenv.cfg" && dir != root {
                    continue 'walk;
                }
                if let Some(kind) = manifest(&lower) {
                    evidence.entry(kind).or_default().push(name);
                } else {
                    let kind = match lower.rsplit_once('.').map(|(_, ext)| ext) {
                        Some("py" | "pyw") => "Python",
                        Some("js" | "ts" | "mjs" | "cjs" | "jsx" | "tsx") => "JS/TS",
                        _ => continue,
                    };
                    scripts
                        .entry(kind)
                        .and_modify(|old: &mut String| *old = old.clone().min(name.clone()))
                        .or_insert(name);
                }
            }
        }
        if evidence.is_empty() && (repo || !inside_component) {
            for (kind, name) in scripts {
                evidence.insert(kind, vec![name]);
            }
        }
        let mut project = if repo {
            Some(directory.clone())
        } else {
            parent
        };
        let covered = !evidence.is_empty() || (!repo && inside_component);
        if !evidence.is_empty() {
            for files in evidence.values_mut() {
                files.sort();
            }
            let group = project.get_or_insert_with(|| directory.clone()).clone();
            output.push(Component {
                directory,
                project: group,
                evidence,
            });
        }
        pending.extend(
            children
                .into_iter()
                .map(|child| (child, project.clone(), covered)),
        );
    }
    output.sort_by(|a, b| a.directory.cmp(&b.directory));
    Ok(output)
}
