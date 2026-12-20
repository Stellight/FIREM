use super::*;
use std::collections::{BTreeMap, HashSet};

#[derive(Default, Serialize)]
pub(super) struct Size {
    pub bytes: u64,
    pub unique: u64,
    skipped: u64,
    linked: u64,
    protected: bool,
}
impl Size {
    pub fn safe(&self) -> bool {
        self.skipped == 0 && self.linked == 0 && !self.protected
    }
}

#[derive(Default)]
struct Meter {
    seen: HashSet<(u32, u64)>,
    boundaries: BTreeMap<PathBuf, String>,
    redirects: HashSet<PathBuf>,
}

const PY: &str = "__pycache__";
const PACK: &str = "node_modules/.cache/webpack";
const NPM: &str = ".npm/_cacache";

fn npm_entry(base: &Path, p: &Path, dir: bool) -> bool {
    let Ok(relative) = p.strip_prefix(base) else {
        return false;
    };
    let parts: Vec<_> = relative.iter().filter_map(|s| s.to_str()).collect();
    let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|c| c.is_ascii_hexdigit());
    let (segments, tail) = match parts.as_slice() {
        ["tmp"] | ["content-v2"] => return dir,
        ["content-v2", "sha512", rest @ ..] => (rest, 124),
        ["index-v5", rest @ ..] => (rest, 60),
        _ => return false,
    };
    match segments {
        [] => dir,
        [a] => dir && hex(a, 2),
        [a, b] => dir && hex(a, 2) && hex(b, 2),
        [a, b, c] => !dir && hex(a, 2) && hex(b, 2) && hex(c, tail),
        _ => false,
    }
}
fn local_npm(base: &Path) -> bool {
    let Some(config) = local(base, ".npmrc") else {
        return false;
    };
    if !config
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() < 65536)
    {
        return false;
    }
    let Ok(text) = fs::read_to_string(config) else {
        return false;
    };
    let mut caches = text
        .lines()
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| k.trim() == "cache");
    caches
        .next()
        .is_some_and(|(_, v)| matches!(v.trim(), ".npm" | "./.npm"))
        && caches.next().is_none()
}
fn known(cache: &str, base: &Path, p: &Path, dir: bool) -> bool {
    let name = p.file_name().and_then(|v| v.to_str()).unwrap_or("");
    match cache {
        NPM => npm_entry(base, p, dir),
        PY => {
            !dir && name.ends_with(".pyc")
                && name.contains(".cpython-")
                && name.split_once(".cpython-").is_some_and(|(stem, _)| {
                    local(base.parent().unwrap(), &format!("{stem}.py"))
                        .is_some_and(|p| p.is_file())
                })
        }
        PACK => {
            if dir {
                p.parent() == Some(base) && !name.starts_with('.')
            } else {
                name.split_once(".pack").is_some_and(|(stem, ext)| {
                    (stem == "index" || stem.parse::<u32>().is_ok())
                        && matches!(ext, "" | ".br" | ".gz" | ".old")
                })
            }
        }
        _ => true,
    }
}
impl Meter {
    fn measure(&mut self, base: &Path, kind: &str) -> Size {
        let mut s = Size::default();
        let mut stack = vec![base.to_owned()];
        while let Some(path) = stack.pop() {
            let Ok(Some(m)) = files::metadata(&path) else {
                if let Ok(target) = path.canonicalize() {
                    self.redirects.insert(target);
                }
                s.skipped += 1;
                continue;
            };
            if path != base {
                if self.boundaries.contains_key(&path) {
                    s.protected = true;
                    continue;
                }
                let name = path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                if name.starts_with(".firem-")
                    || matches!(name.as_str(), ".git" | "volumes" | "_data")
                    || !known(kind, base, &path, m.is_dir())
                {
                    s.protected = true
                }
            } else if !m.is_dir() {
                s.protected = true
            }
            if m.is_dir() {
                let Ok(entries) = fs::read_dir(&path) else {
                    s.skipped += 1;
                    continue;
                };
                for item in entries {
                    if let Ok(item) = item {
                        stack.push(item.path())
                    } else {
                        s.skipped += 1
                    }
                }
            } else {
                s.bytes += m.len();
                if let Some((volume, index, n)) = fs::File::open(&path)
                    .ok()
                    .and_then(|file| crate::management::identity(&file))
                {
                    if n != 1 {
                        s.linked += 1
                    }
                    if self.seen.insert((volume, index)) {
                        s.unique += m.len()
                    }
                } else {
                    s.skipped += 1
                }
            }
        }
        s
    }
}
pub(super) fn check(path: &Path, kind: &str) -> Result<()> {
    Meter::default()
        .measure(path, kind)
        .safe()
        .then_some(())
        .ok_or(UNSAFE)
}

#[derive(Serialize)]
pub(super) struct Item {
    pub directory: String,
    pub scope: String,
    pub kind: &'static str,
    pub size: Size,
    pub allowed: bool,
    pub snapshot: Option<String>,
}
#[derive(Serialize)]
pub(super) struct Project {
    pub id: String,
    pub path: String,
    pub sleeping: bool,
    pub items: Vec<Item>,
}
pub(super) fn scan(db: &Connection, root: &Path) -> Result<Vec<Project>> {
    let mut stmt=db.prepare("SELECT p.id,p.directory,c.directory,c.evidence FROM projects p JOIN components c ON p.id=c.project_id WHERE p.workspace=? ORDER BY p.directory,c.directory").map_err(|_|STORAGE)?;
    let rows = stmt
        .query_map([root.to_str().ok_or(INVALID)?], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(|_| STORAGE)?;
    let mut projects = BTreeMap::new();
    let mut meter = Meter::default();
    let mut components = vec![];
    for row in rows {
        let (id, path, directory, evidence) = row.map_err(|_| STORAGE)?;
        projects.entry(id.clone()).or_insert(Project {
            id: id.clone(),
            path: path.clone(),
            sleeping: db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sleeping WHERE project=?)",
                    [&id],
                    |r| r.get(0),
                )
                .map_err(|_| STORAGE)?,
            items: vec![],
        });
        for dir in [&path, &directory] {
            if let Some(p) = local(root, dir) {
                meter.boundaries.insert(p, id.clone());
            }
        }
        components.push((id, directory, parse(evidence)?));
    }
    let bases = meter.boundaries.clone();
    let mut caches = vec![];
    for (id, directory, evidence) in &components {
        let project = projects.get_mut(id).unwrap();
        let Some(base) = local(root, directory) else {
            project.items.push(Item {
                directory: directory.clone(),
                scope: String::new(),
                kind: "other",
                size: Size {
                    skipped: 1,
                    ..Size::default()
                },
                allowed: false,
                snapshot: None,
            });
            continue;
        };
        for scope in [".venv", "venv", "node_modules"] {
            let path = base.join(scope);
            let snapshot: Option<String> = db
                .query_row(
                    "SELECT snapshot FROM sleeping WHERE project=? AND directory=? AND scope=?",
                    [id, directory, scope],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|_| STORAGE)?;
            let exists = !matches!(files::metadata(&path), Ok(None));
            if !exists && snapshot.is_none() {
                continue;
            }
            let mut allowed = Slot::resolve(db, root, id, directory, scope).is_ok();
            if snapshot.is_none()
                && scope == "node_modules"
                && components.iter().any(|(_, d, e)| {
                    e.get("JS/TS").is_some()
                        && d != directory
                        && local(root, d).is_some_and(|p| p.starts_with(&base))
                })
            {
                allowed = false
            }
            if scope != "node_modules"
                && exists
                && (!allowed || !local(&path, "Lib/site-packages").is_some_and(|p| p.is_dir()))
            {
                allowed = false
            }
            if scope == "node_modules" && allowed && local(&base, PACK).is_some() {
                caches.push((id.clone(), directory.clone(), PACK));
            }
            meter.boundaries.insert(path, id.clone());
            project.items.push(Item {
                directory: directory.clone(),
                scope: scope.into(),
                kind: "env",
                size: Size::default(),
                allowed,
                snapshot,
            });
        }
        if evidence.get("Python").is_some() && local(&base, PY).is_some() {
            caches.push((id.clone(), directory.clone(), PY));
            meter.boundaries.insert(base.join(PY), id.clone());
        }
        if evidence.get("JS/TS").is_some() && local_npm(&base) {
            if let Some(path) = local(&base, NPM) {
                caches.push((id.clone(), directory.clone(), NPM));
                meter.boundaries.insert(path, id.clone());
            }
        }
    }
    for (path, id) in bases {
        let directory = path
            .strip_prefix(root)
            .map_err(|_| UNSAFE)?
            .to_str()
            .ok_or(UNSAFE)?
            .replace('\\', "/");
        let size = meter.measure(&path, "other");
        projects.get_mut(&id).unwrap().items.push(Item {
            directory: if directory.is_empty() {
                ".".into()
            } else {
                directory
            },
            scope: String::new(),
            kind: "other",
            size,
            allowed: false,
            snapshot: None,
        });
    }
    for project in projects.values_mut() {
        for item in project.items.iter_mut().filter(|i| i.kind == "env") {
            let path = local(root, &item.directory).ok_or(STALE)?.join(&item.scope);
            if !matches!(files::metadata(&path), Ok(None)) {
                item.size = meter.measure(&path, "env");
                item.allowed &= item.size.safe();
            }
        }
    }
    for (id, directory, scope) in caches {
        let project = projects.get_mut(&id).unwrap();
        let path = local(root, &directory)
            .and_then(|p| local(&p, scope))
            .ok_or(STALE)?;
        let size = meter.measure(&path, scope);
        let allowed = !project.sleeping
            && size.safe()
            && size.bytes > 0
            && (scope != PACK
                || project
                    .items
                    .iter()
                    .any(|i| i.directory == directory && i.scope == "node_modules" && i.allowed));
        project.items.push(Item {
            directory,
            scope: scope.into(),
            kind: "cache",
            size,
            allowed,
            snapshot: None,
        });
    }
    for project in projects.values_mut() {
        for item in project.items.iter_mut().filter(|i| i.allowed) {
            if let Some(path) = local(root, &item.directory).and_then(|p| local(&p, &item.scope)) {
                if meter
                    .redirects
                    .iter()
                    .any(|target| target.starts_with(&path) || path.starts_with(target))
                {
                    item.allowed = false;
                    item.size.protected = true;
                }
            }
        }
    }
    Ok(projects.into_values().collect())
}
