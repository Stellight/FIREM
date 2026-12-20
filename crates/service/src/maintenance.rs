use crate::{automation, Fault, STORAGE};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::{Read, Write},
    path::Path,
};
use uuid::Uuid;

const BAD: Fault = (-32801, "备份格式、路径映射或配置无效");
const IO: Fault = (
    -32802,
    "无法读写文件，请检查权限、文件大小，导出时请使用新文件名",
);
const LIMIT: u64 = 16 * 1024 * 1024;
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Backup {
    format: u32,
    projects: Vec<Project>,
    automation: Option<Value>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Project {
    id: String,
    directory: String,
    tags: Vec<String>,
    favorite: bool,
    components: Vec<String>,
}
fn export(db: &Connection, ws: &str, path: &Path) -> Result<Value, Fault> {
    let mut stmt=db.prepare("SELECT p.id,p.directory,p.tags,p.favorite,c.directory,EXISTS(SELECT 1 FROM sleeping WHERE project=p.id) FROM projects p JOIN components c ON p.id=c.project_id WHERE workspace=? ORDER BY p.directory,c.directory").map_err(|_|STORAGE)?;
    let mut rows = stmt.query([ws]).map_err(|_| STORAGE)?;
    let mut projects = Vec::<Project>::new();
    while let Some(row) = rows.next().map_err(|_| STORAGE)? {
        if row.get::<_, bool>(5).map_err(|_| STORAGE)? {
            return Err((-32803, "请先唤醒休眠项目再导出"));
        }
        let id: String = row.get(0).map_err(|_| STORAGE)?;
        if projects.last().is_none_or(|p| p.id != id) {
            projects.push(Project {
                id,
                directory: row.get(1).map_err(|_| STORAGE)?,
                tags: serde_json::from_str(&row.get::<_, String>(2).map_err(|_| STORAGE)?)
                    .map_err(|_| STORAGE)?,
                favorite: row.get(3).map_err(|_| STORAGE)?,
                components: vec![],
            });
        }
        projects
            .last_mut()
            .unwrap()
            .components
            .push(row.get(4).map_err(|_| STORAGE)?);
    }
    if projects.is_empty() {
        return Err((-32804, "当前工作区没有已导入的项目"));
    }
    let count = projects.len();
    let automation = db
        .query_row(
            "SELECT settings FROM automation WHERE workspace=?",
            [ws],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(|_| STORAGE)?
        .map(|raw| automation::portable(&raw))
        .transpose()?;
    let bytes = serde_json::to_vec_pretty(&Backup {
        format: 1,
        projects,
        automation,
    })
    .map_err(|_| BAD)?;
    if bytes.len() as u64 > LIMIT || path.extension().and_then(|s| s.to_str()) != Some("json") {
        return Err(IO);
    }
    let mut file = File::create_new(path).map_err(|_| IO)?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| IO)?;
    Ok(json!({"count":count,"path":path}))
}
fn relative(s: &str) -> bool {
    s == "."
        || s.split('/').all(|part| {
            !part.is_empty()
                && !part.ends_with(['.', ' '])
                && !part.contains(['\\', ':'])
                && !part.contains(char::is_control)
        })
}
fn remap(old: &str, new: &str, c: &str) -> Result<String, Fault> {
    if !relative(c) {
        return Err(BAD);
    }
    if old == c {
        return Ok(new.to_owned());
    }
    let tail = if old == "." {
        c
    } else {
        c.strip_prefix(old)
            .and_then(|s| s.strip_prefix('/'))
            .ok_or(BAD)?
    };
    Ok(if new == "." {
        tail.into()
    } else {
        format!("{new}/{tail}")
    })
}
pub(crate) fn status(db: &Connection, ws: &str) -> Result<Value, Fault> {
    let (projects,sleeping,configured):(u64,u64,bool)=db.query_row(
        "SELECT count(*),count(CASE WHEN EXISTS(SELECT 1 FROM sleeping WHERE project=p.id) THEN 1 END),
         EXISTS(SELECT 1 FROM automation WHERE workspace=?1) FROM projects p WHERE workspace=?1",
        [ws],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(|_|STORAGE)?;
    Ok(
        json!({"projects":projects,"sleeping":sleeping,"canExport":projects>0 && sleeping==0,
        "emptyTarget":projects==0,"canImportRules":projects==0 && !configured,
        "version":env!("CARGO_PKG_VERSION"),"platform":format!("{}-{}",std::env::consts::OS,std::env::consts::ARCH),
        "verificationConfigured":option_env!("FIREM_UPDATE_PUBLIC_KEY").is_some_and(|k|k.len()==64),
        "testKey":option_env!("FIREM_SIGNING_MODE")==Some("test")}),
    )
}

pub fn handle(db: &mut Connection, root: &Path, args: &Value) -> Result<Value, Fault> {
    let ws = root.to_str().ok_or(BAD)?;
    if args["op"] == "status" {
        return status(db, ws);
    }
    let path = Path::new(args["path"].as_str().ok_or(IO)?);
    let apply = match args["op"].as_str() {
        Some("verify") => return crate::updates::verify(path),
        Some("export") => {
            let tx = db.transaction().map_err(|_| STORAGE)?;
            return export(&tx, ws, path);
        }
        Some("preview" | "inspectBackup") => false,
        Some("apply") => true,
        _ => return Err(BAD),
    };
    let mut bytes = vec![];
    File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|_| IO)?;
    if bytes.len() as u64 > LIMIT {
        return Err(IO);
    }
    let backup: Backup = serde_json::from_slice(&bytes).map_err(|_| BAD)?;
    if backup.format != 1 || backup.projects.is_empty() {
        return Err(BAD);
    }
    // All entry points must accept the same backup identities and component boundaries.
    {
        // Structural inspection only. Applying still requires a fresh mapped preview.
        let mut ids = HashSet::new();
        let mut directories = HashSet::new();
        let mut components = HashSet::new();
        for project in &backup.projects {
            if !ids.insert(Uuid::parse_str(&project.id).map_err(|_| BAD)?)
                || !relative(&project.directory)
                || !directories.insert(&project.directory)
                || project.components.is_empty()
            {
                return Err(BAD);
            }
            crate::management::validated_tags(&json!({"tags":project.tags}))?.ok_or(BAD)?;
            for dir in &project.components {
                if !components.insert(dir)
                    || remap(&project.directory, &project.directory, dir)? != *dir
                {
                    return Err(BAD);
                }
            }
        }
        let rules = match &backup.automation {
            None => 0,
            Some(value) => automation::portable(&value.to_string())?["rules"]
                .as_array()
                .ok_or(BAD)?
                .len(),
        };
        if args["op"] == "inspectBackup" {
            return Ok(
                json!({"format":backup.format,"projects":ids.len(),"components":components.len(),
            "rules":rules,"size":bytes.len(),"requiresPreview":true}),
            );
        }
    }
    let mut mapping: BTreeMap<String, String> =
        serde_json::from_value(args.get("mapping").cloned().unwrap_or(json!({})))
            .map_err(|_| BAD)?;
    for flag in ["copy", "rules"] {
        if args.get(flag).is_some_and(|v| !v.is_boolean()) {
            return Err(BAD);
        }
    }
    let copy = args["copy"] == true;
    let available: HashMap<_, _> = firem_core::scan(root)
        .map_err(|_| IO)?
        .into_iter()
        .map(|c| (c.directory, c.evidence))
        .collect();
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| STORAGE)?;
    if tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE workspace=?)",
            [ws],
            |r| r.get::<_, bool>(0),
        )
        .map_err(|_| STORAGE)?
    {
        return Err((-32805, "为避免覆盖，请切换到尚未导入项目的目标工作区"));
    }
    let mut hash = Sha256::new();
    hash.update(&bytes);
    let mut used = HashSet::new();
    let mut ids = HashMap::new();
    let mut rows = vec![];
    let mut blocked = false;
    let mut destinations = HashSet::new();
    for p in backup.projects {
        let target = mapping.remove(&p.id).unwrap_or_else(|| p.directory.clone());
        let id = if copy {
            Uuid::new_v4().to_string()
        } else {
            p.id.clone()
        };
        ids.insert(p.id.clone(), id.clone());
        let mut errors = vec![];
        if !relative(&target) || !destinations.insert(target.clone()) {
            errors.push("目标路径无效或重复".to_string())
        }
        if tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?)",
                [&id],
                |r| r.get::<_, bool>(0),
            )
            .map_err(|_| STORAGE)?
        {
            errors.push("标识已存在，可选择创建副本".to_string())
        }
        let mut components = vec![];
        for c in &p.components {
            let dir = remap(&p.directory, &target, c)?;
            if !used.insert(dir.clone()) || !available.contains_key(&dir) {
                errors.push(format!("组件缺失或重复 · {dir}"))
            }
            components.push(dir);
        }
        if errors.is_empty() {
            let tags = crate::management::validated_tags(&json!({"tags":p.tags}))?.ok_or(BAD)?;
            tx.execute(
                "INSERT INTO projects(id,workspace,directory,tags,favorite) VALUES(?,?,?,?,?)",
                params![id, ws, target, tags, p.favorite],
            )
            .map_err(|_| STORAGE)?;
            for dir in &components {
                hash.update(json!(available[dir]).to_string());
                tx.execute(
                    "INSERT INTO components(project_id,directory,evidence) VALUES(?,?,?)",
                    params![id, dir, json!(available[dir]).to_string()],
                )
                .map_err(|_| STORAGE)?;
            }
        } else {
            blocked = true
        }
        rows.push(json!({"id":p.id,"source":p.directory,"target":target,"components":components,"errors":errors}));
    }
    if !mapping.is_empty() {
        return Err(BAD);
    }
    let rules = backup
        .automation
        .as_ref()
        .and_then(|v| v["rules"].as_array())
        .map_or(0, Vec::len);
    if !blocked && args["rules"] == true {
        if let Some(settings) = backup.automation {
            automation::restore_settings(&tx, ws, settings, &ids)?
        }
    }
    hash.update(json!([ws, copy, args["rules"], rows]).to_string());
    let token = format!("{:x}", hash.finalize());
    if apply {
        if blocked || args["token"] != token || args["confirm"] != true {
            return Err((-32806, "预览已失效，请重新检查映射并确认"));
        }
        tx.commit().map_err(|_| STORAGE)?;
    }
    let conflicts = rows
        .iter()
        .filter(|r| r["errors"].as_array().is_some_and(|e| !e.is_empty()))
        .count();
    Ok(
        json!({"rows":rows,"rules":rules,"blocked":blocked,"token":token,"applied":apply,
        "summary":{"projects":rows.len(),"components":used.len(),"conflicts":conflicts,"copy":copy,
        "importRules":args["rules"]==true && rules>0}}),
    )
}
