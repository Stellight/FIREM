mod node;
mod python;
use crate::management::local;
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::Path,
};

#[derive(Default, Clone, Serialize)]
struct Package {
    declared: Option<String>,
    locked: Option<String>,
    installed: Option<String>,
    sources: BTreeSet<String>,
    via: BTreeSet<String>,
    #[serde(skip)]
    requires: Vec<(String, String)>,
    #[serde(skip)]
    uncertain: bool,
    status: &'static str,
}
type Packages = BTreeMap<String, Package>;

#[derive(Serialize)]
pub struct Environment {
    directory: String,
    runtime: Value,
    packages: Packages,
}

fn text(dir: &Path, relative: &str) -> Option<String> {
    let path = local(dir, relative)?;
    if !path.is_file() {
        return None;
    }
    let limit = 8 * 1024 * 1024;
    let mut data = String::new();
    fs::File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_string(&mut data)
        .ok()?;
    (data.len() <= limit as usize).then(|| data.trim_start_matches('\u{feff}').to_owned())
}

fn entries(dir: &Path) -> Option<Vec<String>> {
    let mut names = fs::read_dir(dir)
        .ok()?
        .map(|e| e.ok()?.file_name().into_string().ok())
        .collect::<Option<Vec<_>>>()?;
    names.sort();
    Some(names)
}

pub(crate) fn satisfies(kind: &str, req: &str, actual: &str) -> Option<bool> {
    if kind == "Python" {
        let v = actual.parse::<pep440_rs::Version>().ok()?;
        if req == "*" {
            return Some(true);
        }
        Some(
            req.parse::<pep440_rs::VersionSpecifiers>()
                .ok()?
                .contains(&v),
        )
    } else {
        let v = node_semver::Version::parse(actual).ok()?;
        if req.contains(':') || req.contains('/') {
            return None;
        }
        Some(v.satisfies(&node_semver::Range::parse(req).ok()?))
    }
}

fn compare(kind: &str, p: &Package, complete: bool) -> &'static str {
    if p.uncertain {
        return "unknown";
    }
    let Some(actual) = p.installed.as_deref() else {
        return if complete && p.declared.is_some() {
            "missing"
        } else {
            "unknown"
        };
    };
    let lock = p.locked.as_deref().map(|v| {
        if kind == "Python" {
            satisfies(kind, &format!("=={v}"), actual)
        } else {
            node_semver::Version::parse(v)
                .ok()
                .zip(node_semver::Version::parse(actual).ok())
                .map(|(a, b)| a == b)
        }
    });
    let req = p.declared.as_deref().map(|v| satisfies(kind, v, actual));
    if req == Some(Some(false)) {
        return "mismatch";
    }
    if lock == Some(Some(false)) {
        return "lockMismatch";
    }
    if req == Some(None) || lock == Some(None) {
        return "unknown";
    }
    if lock.is_none() && req.is_none() {
        return "installed";
    }
    "match"
}

struct Runtime {
    kind: &'static str,
    scope: String,
    version: Option<String>,
    requirement: Option<String>,
    executable: Option<String>,
    notes: Vec<String>,
}
impl Runtime {
    fn finish(self, dir: &str, mut packages: Packages, complete: bool) -> Environment {
        let mut edges = vec![];
        for (name, p) in &mut packages {
            p.status = compare(self.kind, p, complete);
            for (child, spec) in p.requires.drain(..) {
                edges.push((name.clone(), child, spec))
            }
        }
        let mut diagnostics = vec![];
        let mut constraints = vec![];
        for (parent, child, spec) in edges {
            let p = packages.entry(child.clone()).or_insert_with(|| Package {
                status: "unknown",
                ..Default::default()
            });
            p.via.insert(parent.clone());
            let safe = if spec.contains([':', '/', '@']) || spec.len() > 128 {
                "非版本来源"
            } else {
                &spec
            };
            let matches = p
                .installed
                .as_deref()
                .and_then(|v| satisfies(self.kind, safe, v));
            let edge = json!({"parent":parent,"name":child,"spec":safe});
            if matches != Some(true) {
                let code = if matches == Some(false) {
                    "conflict"
                } else if complete && p.installed.is_none() {
                    "missing"
                } else {
                    "unknown"
                };
                diagnostics.push(json!({"code":code,"name":child,"parent":parent,"spec":safe,"actual":p.installed}));
            }
            constraints.push(edge);
        }
        for (name, p) in &packages {
            if let (Some(declared), Some(locked)) = (&p.declared, &p.locked) {
                if satisfies(self.kind, declared, locked) == Some(false) {
                    diagnostics.push(
                        json!({"code":"lockConflict","name":name,"spec":declared,"actual":locked}),
                    );
                }
            }
            if matches!(p.status, "mismatch" | "lockMismatch" | "missing") {
                diagnostics.push(json!({"code":p.status,"name":name,"spec":if p.status=="lockMismatch"{&p.locked}else{&p.declared},"actual":p.installed}));
            }
        }
        let compatible = self
            .version
            .as_deref()
            .zip(self.requirement.as_deref())
            .and_then(|(v, r)| satisfies(self.kind, r, v));
        if compatible == Some(false) {
            diagnostics.push(json!({"code":"runtime","name":self.kind,"spec":self.requirement,"actual":self.version}))
        }
        let runtime = json!({"constraints":constraints,"diagnostics":diagnostics,"kind":self.kind,"scope":self.scope,"version":self.version,"requirement":self.requirement,
            "executable":self.executable,"compatible":compatible,"complete":complete,"notes":self.notes});
        Environment {
            directory: dir.into(),
            runtime,
            packages,
        }
    }
}

pub fn probe(dir: &Path, relative: &str, kind: &str, out: &mut Vec<Environment>) {
    match kind {
        "Python" => out.extend(python::probe(dir, relative)),
        "JS/TS" => out.push(node::probe(dir, relative)),
        _ => (),
    }
}

pub fn save(
    db: &mut Connection,
    id: &str,
    now: u64,
    items: &[Environment],
) -> rusqlite::Result<()> {
    let tx = db.transaction()?;
    tx.execute("DELETE FROM environments WHERE project_id=?1", [id])?;
    insert(&tx, id, now, items)?;
    tx.commit()
}
pub(crate) fn insert(
    tx: &Connection,
    id: &str,
    now: u64,
    items: &[Environment],
) -> rusqlite::Result<()> {
    {
        let mut insert=tx.prepare("INSERT INTO dependencies(environment_id,name,declared,locked,installed,status,evidence) VALUES(?1,?2,?3,?4,?5,?6,?7)")?;
        for item in items {
            tx.execute("INSERT INTO environments(project_id,directory,checked_at,details) VALUES(?1,?2,?3,?4)",params![id,item.directory,now,item.runtime.to_string()])?;
            let env = tx.last_insert_rowid();
            for (name, p) in &item.packages {
                let evidence = json!({"sources":p.sources,"via":p.via});
                insert.execute(params![
                    env,
                    name,
                    p.declared,
                    p.locked,
                    p.installed,
                    p.status,
                    evidence.to_string()
                ])?;
            }
        }
    }
    Ok(())
}

pub fn cached(db: &Connection, id: &str) -> rusqlite::Result<Value> {
    let mut stmt = db.prepare(
        "SELECT id,directory,checked_at,details FROM environments WHERE project_id=?1 ORDER BY directory,id",
    )?;
    let mut rows = stmt.query([id])?;
    let mut deps=db.prepare("SELECT name,declared,locked,installed,status,evidence FROM dependencies WHERE environment_id=?1 ORDER BY name")?;
    let mut environments = vec![];
    let mut checked = None::<u64>;
    let mut component_times = json!({});
    let decode = |raw: String| {
        serde_json::from_str::<Value>(&raw).map_err(|_| rusqlite::Error::InvalidQuery)
    };
    while let Some(row) = rows.next()? {
        let mut packages = serde_json::Map::new();
        let mut records = deps.query([row.get::<_, i64>(0)?])?;
        while let Some(r) = records.next()? {
            let mut p = decode(r.get(5)?)?;
            for (i, key) in ["declared", "locked", "installed", "status"]
                .iter()
                .enumerate()
            {
                p[*key] = json!(r.get::<_, Option<String>>(i + 1)?);
            }
            packages.insert(r.get(0)?, p);
        }
        checked = Some(checked.unwrap_or_default().max(row.get(2)?));
        component_times[row.get::<_, String>(1)?] = json!(row.get::<_, i64>(2)?);
        environments.push(json!({"directory":row.get::<_,String>(1)?,"runtime":decode(row.get(3)?)?,"packages":packages}));
    }
    Ok(
        json!({"cached":true,"environments":environments,"checkedAt":checked,"componentTimes":component_times}),
    )
}
