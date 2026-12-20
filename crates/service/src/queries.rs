//! Read models for the owner RPC. One SQLite snapshot per request, no filesystem probes.
mod access;
use crate::{library, management::MISSING, Fault, STORAGE};
use rusqlite::{params, params_from_iter, types::Value as Sql, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};

const BAD: Fault = (-32602, "查询参数无效，请检查项目、环境和分页范围");
const GONE: Fault = (-32006, "环境或依赖已更新，请重新加载索引");
type Result<T> = std::result::Result<T, Fault>;

fn read<T: DeserializeOwned>(v: &Value) -> Result<T> {
    serde_json::from_value(if v.is_null() { json!({}) } else { v.clone() }).map_err(|_| BAD)
}
fn decode(s: String) -> Result<Value> {
    serde_json::from_str(&s).map_err(|_| STORAGE)
}
fn nonempty(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 4096 && !s.contains('\0')
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Page {
    offset: u32,
    limit: Option<u32>,
}
impl Page {
    fn size(&self) -> Result<usize> {
        let n = self.limit.unwrap_or(60);
        if !(1..=200).contains(&n) {
            return Err(BAD);
        }
        Ok(n as usize)
    }
    fn output(&self, total: usize, items: Vec<Value>) -> Value {
        let end = self.offset as usize + items.len();
        json!({"cached":true,"items":items,"total":total,"offset":self.offset,"nextOffset":(end<total).then_some(end)})
    }
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Filter {
    name: Option<String>,
    installed: Option<String>,
    status: Option<String>,
    mode: Option<String>,
    directory: Option<String>,
    scope: Option<String>,
}
struct Predicate {
    sql: String,
    values: Vec<Sql>,
}
impl Predicate {
    fn add(&mut self, clause: &str, value: &str) {
        self.sql.push_str(" AND ");
        self.sql.push_str(clause);
        self.values.push(value.to_owned().into());
    }
}
impl Filter {
    fn predicate(&self, workspace: &str) -> Result<Predicate> {
        let mut p = Predicate {
            sql: "p.workspace=?".into(),
            values: vec![workspace.to_owned().into()],
        };
        for (field, val) in [
            ("d.name=?", &self.name),
            ("d.installed=?", &self.installed),
            ("d.status=?", &self.status),
            ("e.directory=?", &self.directory),
        ] {
            if let Some(v) = val {
                if !nonempty(v) {
                    return Err(BAD);
                }
                p.add(field, v);
            }
        }
        if let Some(s) = &self.scope {
            if s.len() > 512 {
                return Err(BAD);
            }
            p.add("coalesce(json_extract(e.details,'$.scope'),'')=?", s);
        }
        p.sql.push_str(match self.mode.as_deref().unwrap_or("all") {
            "all" => "",
            "different" => " AND d.status IN ('missing','mismatch','lockMismatch')",
            "direct" => " AND d.declared IS NOT NULL",
            "installed" => " AND d.installed IS NOT NULL",
            "unknown" => " AND d.status='unknown'",
            _ => return Err(BAD),
        });
        Ok(p)
    }
}
const JOIN: &str = " FROM dependencies d JOIN environments e ON d.environment_id=e.id
    JOIN projects p ON p.id=e.project_id WHERE ";

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Search {
    query: String,
    tag: Option<String>,
    kind: Option<String>,
    favorite: Option<bool>,
    sleeping: Option<bool>,
    filter: Option<Filter>,
    page: Page,
}
fn projects(db: &Connection, root: &str, q: Search) -> Result<Value> {
    let size = q.page.size()?;
    if q.query.len() > 512 {
        return Err(BAD);
    }
    let mut ids = HashSet::<String>::new();
    if let Some(f) = &q.filter {
        let p = f.predicate(root)?;
        let sql = format!("SELECT DISTINCT e.project_id{JOIN}{}", p.sql);
        let mut stmt = db.prepare(&sql).map_err(|_| STORAGE)?;
        for id in stmt
            .query_map(params_from_iter(&p.values), |r| r.get::<_, String>(0))
            .map_err(|_| STORAGE)?
        {
            ids.insert(id.map_err(|_| STORAGE)?);
        }
    }
    let words = q.query.to_lowercase();
    let mut total = 0;
    let mut items = vec![];
    for c in library::cards(db, root).map_err(|_| STORAGE)? {
        if q.favorite.is_some_and(|v| v != c.favorite)
            || q.sleeping.is_some_and(|v| v != c.sleeping)
            || q.tag.as_ref().is_some_and(|t| !c.tags.contains(t))
            || q.kind.as_ref().is_some_and(|k| !c.kinds.contains(k))
            || q.filter.is_some() && !ids.contains(&c.id)
        {
            continue;
        }
        if !words.is_empty() {
            let content = format!(
                "{}\n{}\n{}\n{}",
                c.project,
                c.search,
                c.kinds.join("\n"),
                c.tags.join("\n")
            )
            .to_lowercase();
            if !words.split_whitespace().all(|w| content.contains(w)) {
                continue;
            }
        }
        if total >= q.page.offset as usize && items.len() < size {
            items.push(json!(c))
        }
        total += 1;
    }
    Ok(q.page.output(total, items))
}
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Packages {
    id: Option<String>,
    query: String,
    filter: Filter,
    page: Page,
}

fn dependencies(db: &Connection, root: &str, q: Packages) -> Result<Value> {
    let size = q.page.size()?;
    if q.query.len() > 512 || q.id.is_none() && q.filter.name.is_none() {
        return Err(BAD);
    }
    let mut p = q.filter.predicate(root)?;
    if let Some(id) = &q.id {
        require_project(db, root, id)?;
        p.add("p.id=?", id);
    }
    if !q.query.trim().is_empty() {
        p.add("instr(lower(d.name),lower(?))>0", q.query.trim())
    }
    let select = format!("{JOIN}{}", p.sql);
    let total: usize = db
        .query_row(
            &format!("SELECT count(*){select}"),
            params_from_iter(&p.values),
            |r| r.get(0),
        )
        .map_err(|_| STORAGE)?;
    // Only decode evidence for rows on the requested page.
    let sql=format!("WITH page AS MATERIALIZED (
      SELECT d.rowid AS k, CASE WHEN d.status IN ('missing','mismatch','lockMismatch') THEN 0
        WHEN d.status='unknown' THEN 1 WHEN d.declared IS NOT NULL THEN 2 ELSE 3 END AS rank,
        p.directory AS project,e.directory AS component,e.id AS env,d.name AS package
      {select} ORDER BY rank,package COLLATE NOCASE,package,project,component,env LIMIT ? OFFSET ?)
      SELECT e.project_id,page.project,page.component,json_extract(e.details,'$.scope'),
        json_extract(e.details,'$.kind'),e.checked_at,d.name,d.declared,d.locked,d.installed,d.status,d.evidence
      FROM page JOIN dependencies d ON d.rowid=page.k JOIN environments e ON e.id=page.env
      ORDER BY page.rank,page.package COLLATE NOCASE,page.package,page.project,page.component,page.env");
    p.values.push((size as i64).into());
    p.values.push((q.page.offset as i64).into());
    let mut stmt = db.prepare(&sql).map_err(|_| STORAGE)?;
    let mut rows = stmt
        .query(params_from_iter(&p.values))
        .map_err(|_| STORAGE)?;
    let mut items = vec![];
    while let Some(r) = rows.next().map_err(|_| STORAGE)? {
        let s = |i: usize| r.get::<_, Option<String>>(i).map_err(|_| STORAGE);
        let evidence = decode(s(11)?.ok_or(STORAGE)?)?;
        items.push(json!({"id":s(0)?,"project":s(1)?,"directory":s(2)?,"scope":s(3)?,"kind":s(4)?,
          "checkedAt":r.get::<_,i64>(5).map_err(|_|STORAGE)?,"name":s(6)?,"declared":s(7)?,
          "locked":s(8)?,"installed":s(9)?,"status":s(10)?,"via":evidence["via"],"sources":evidence["sources"]}));
    }
    Ok(q.page.output(total, items))
}

fn require_project(db: &Connection, root: &str, id: &str) -> Result<()> {
    db.query_row(
        "SELECT 1 FROM projects WHERE workspace=? AND id=?",
        params![root, id],
        |_| Ok(()),
    )
    .optional()
    .map_err(|_| STORAGE)?
    .ok_or(MISSING)
}

fn slim(runtime: &mut Value) {
    if let Some(obj) = runtime.as_object_mut() {
        obj.remove("constraints");
        let n = obj
            .remove("diagnostics")
            .and_then(|v| v.as_array().map(Vec::len))
            .unwrap_or(0);
        obj.insert("diagnosticCount".into(), json!(n));
    }
}
pub fn compact(report: &mut Value) {
    if let Some(envs) = report["environments"].as_array_mut() {
        for env in envs {
            if let Some(Value::Object(packages)) =
                env.as_object_mut().and_then(|m| m.remove("packages"))
            {
                env["packageCount"] = json!(packages.len());
                env["differences"] = json!(packages
                    .values()
                    .filter(|p| matches!(
                        p["status"].as_str(),
                        Some("mismatch" | "lockMismatch" | "missing")
                    ))
                    .count());
            }
            slim(&mut env["runtime"]);
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    id: String,
}
fn summary(db: &Connection, root: &str, q: Project) -> Result<Value> {
    require_project(db, root, &q.id)?;
    let mut stmt=db.prepare("SELECT e.directory,e.details,e.checked_at,
        (SELECT count(*) FROM dependencies d WHERE d.environment_id=e.id),
        (SELECT count(*) FROM dependencies d WHERE d.environment_id=e.id AND d.status IN ('mismatch','lockMismatch','missing'))
        FROM environments e WHERE project_id=? ORDER BY e.directory,e.id").map_err(|_|STORAGE)?;
    let mut rows = stmt.query([q.id]).map_err(|_| STORAGE)?;
    let mut envs = vec![];
    let mut checked = None;
    while let Some(r) = rows.next().map_err(|_| STORAGE)? {
        let mut runtime = decode(r.get(1).map_err(|_| STORAGE)?)?;
        slim(&mut runtime);
        let t: i64 = r.get(2).map_err(|_| STORAGE)?;
        checked = checked.max(Some(t));
        envs.push(json!({"directory":r.get::<_,String>(0).map_err(|_|STORAGE)?,"runtime":runtime,
            "checkedAt":t,"packageCount":r.get::<_,i64>(3).map_err(|_|STORAGE)?,"differences":r.get::<_,i64>(4).map_err(|_|STORAGE)?}));
    }
    Ok(json!({"cached":true,"environments":envs,"checkedAt":checked}))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    id: String,
    directory: String,
    scope: String,
}
impl Target {
    fn resolve(&self, db: &Connection, root: &str) -> Result<i64> {
        require_project(db, root, &self.id)?;
        db.query_row("SELECT id FROM environments WHERE project_id=? AND directory=? AND coalesce(json_extract(details,'$.scope'),'')=?",
        params![self.id,self.directory,self.scope],|r|r.get(0)).optional().map_err(|_|STORAGE)?.ok_or(GONE)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Diagnostics {
    target: Target,
    #[serde(default)]
    page: Page,
}
fn diagnostics(db: &Connection, root: &str, q: Diagnostics) -> Result<Value> {
    let size = q.page.size()?;
    let env = q.target.resolve(db, root)?;
    let raw:String=db.query_row("SELECT coalesce(json_extract(details,'$.diagnostics'),'[]') FROM environments WHERE id=?",[env],|r|r.get(0)).map_err(|_|STORAGE)?;
    let items: Vec<Value> = serde_json::from_str(&raw).map_err(|_| STORAGE)?;
    Ok(q.page.output(
        items.len(),
        items
            .into_iter()
            .skip(q.page.offset as usize)
            .take(size)
            .collect(),
    ))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PathQuery {
    target: Target,
    name: String,
}
fn introduction(db: &Connection, root: &str, q: PathQuery) -> Result<Value> {
    if !nonempty(&q.name) {
        return Err(BAD);
    }
    let env = q.target.resolve(db, root)?;
    let mut stmt=db.prepare("SELECT declared IS NOT NULL,evidence FROM dependencies WHERE environment_id=? AND name=?").map_err(|_|STORAGE)?;
    let mut children = HashMap::from([(q.name.clone(), None)]);
    let mut queue = VecDeque::from([q.name.clone()]);
    let mut truncated = false;
    while let Some(name) = queue.pop_front() {
        let record = stmt
            .query_row(params![env, name], |r| {
                Ok((r.get::<_, bool>(0)?, r.get::<_, String>(1)?))
            })
            .optional()
            .map_err(|_| STORAGE)?;
        let Some((direct, evidence)) = record else {
            if name == q.name {
                return Err(GONE);
            }
            continue;
        };
        if direct {
            let mut path = vec![];
            let mut next = Some(name);
            while let Some(key) = next {
                next = children.remove(&key).flatten();
                path.push(key);
            }
            return Ok(json!({"path":path,"truncated":truncated}));
        }
        let v = decode(evidence)?;
        if let Some(via) = v["via"].as_array() {
            for parent in via.iter().filter_map(Value::as_str) {
                if children.contains_key(parent) {
                    continue;
                }
                if children.len() >= 4096 {
                    truncated = true;
                    break;
                }
                children.insert(parent.to_owned(), Some(name.clone()));
                queue.push_back(parent.to_owned());
            }
        }
    }
    Ok(json!({"path":[],"truncated":truncated}))
}
pub fn handle(db: &mut Connection, root: &str, method: &str, args: &Value) -> Result<Value> {
    let tx = db.transaction().map_err(|_| STORAGE)?;
    match method {
        "v1.workspaceStatus" => access::status(&tx, root, read(args)?),
        "v1.accessLog" => access::log(&tx, root, read(args)?),
        "v1.activity" => activity(&tx, root, read(args)?),
        "v1.projectSearch" => projects(&tx, root, read(args)?),
        "v1.dependencySearch" => dependencies(&tx, root, read(args)?),
        "v1.environmentSummary" => summary(&tx, root, read(args)?),
        "v1.diagnostics" => diagnostics(&tx, root, read(args)?),
        "v1.dependencyPath" => introduction(&tx, root, read(args)?),
        _ => Err(BAD),
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct Activity {
    id: Option<String>,
    kind: Option<String>,
    status: Option<String>,
    rule_id: Option<String>,
    page: Page,
}

// Do not read snapshot manifests, resource fingerprints or automation settings
// into the history page. Validate project membership again when taking action.
const ACTIVITY: &str = "
WITH history(kind,seq,project,directory,scope,created,status,plan,operation,source,checkpoint,
             rule,label,trigger_kind,started,finished,note,expires) AS (
 SELECT 'snapshot',s.rowid,s.project,s.directory,s.scope,s.created,s.status,s.id,
        CASE WHEN s.profile IS NULL THEN 'restore' ELSE 'switch' END,s.source,s.checkpoint,
        NULL,t.label,NULL,NULL,NULL,NULL,NULL
 FROM snapshot_plans s JOIN projects p ON p.id=s.project
 LEFT JOIN snapshots t ON t.id=s.source AND t.project=s.project
 WHERE p.workspace=?1 AND (?2 IS NULL OR s.project=?2)
 UNION ALL
 SELECT 'resources',r.rowid,p.id,NULL,NULL,r.created,
        CASE WHEN r.status='pending' AND r.created+900<?6 THEN 'expired' ELSE r.status END,
        r.id,json_extract(r.request,'$.operation'),NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,r.created+900
 FROM resource_plans r JOIN projects p ON p.id=json_extract(r.request,'$.id') AND p.workspace=r.workspace
 WHERE r.workspace=?1 AND (?2 IS NULL OR p.id=?2)
 UNION ALL
 SELECT 'automation',j.id,j.project,j.directory,NULL,j.created,j.state,NULL,NULL,NULL,NULL,
        j.rule,j.label,j.trigger_kind,j.started,j.finished,j.note,NULL
 FROM jobs j WHERE j.workspace=?1 AND (?2 IS NULL OR j.project=?2)
)
SELECT * FROM history WHERE (?3 IS NULL OR kind=?3) AND (?4 IS NULL OR status=?4)
 AND (?5 IS NULL OR rule=?5)";

fn activity(db: &Connection, root: &str, q: Activity) -> Result<Value> {
    let size = q.page.size()?;
    if let Some(id) = &q.id {
        require_project(db, root, id)?;
    }
    if !matches!(
        q.kind.as_deref(),
        None | Some("snapshot" | "resources" | "automation")
    ) || q.status.as_deref().is_some_and(|s| !nonempty(s))
        || q.rule_id
            .as_deref()
            .is_some_and(|r| !nonempty(r) || q.kind.as_deref().is_some_and(|k| k != "automation"))
    {
        return Err(BAD);
    }
    let now: i64 = db
        .query_row("SELECT unixepoch()", [], |r| r.get(0))
        .map_err(|_| STORAGE)?;
    let total: usize = db
        .query_row(
            &format!("SELECT count(*) FROM ({ACTIVITY})"),
            params![root, q.id, q.kind, q.status, q.rule_id, now],
            |r| r.get(0),
        )
        .map_err(|_| STORAGE)?;
    let mut stmt = db
        .prepare(&format!(
            "{ACTIVITY} ORDER BY created DESC,kind,seq DESC LIMIT ?7 OFFSET ?8"
        ))
        .map_err(|_| STORAGE)?;
    let rows = stmt
        .query_map(
            params![
                root,
                q.id,
                q.kind,
                q.status,
                q.rule_id,
                now,
                size,
                q.page.offset
            ],
            |r| {
                let text = |key: &str| r.get::<_, Option<String>>(key);
                let time = |key: &str| r.get::<_, Option<i64>>(key);
                let kind: String = r.get("kind")?;
                let job = if kind == "automation" {
                    time("seq")?
                } else {
                    None
                };
                Ok(
                    json!({"kind":kind,"jobId":job,"planId":text("plan")?,"id":text("project")?,
            "directory":text("directory")?,"scope":text("scope")?,"created":time("created")?,
            "status":text("status")?,"operation":text("operation")?,"snapshotId":text("source")?,
            "checkpoint":text("checkpoint")?,"ruleId":text("rule")?,"label":text("label")?,
            "trigger":text("trigger_kind")?,"started":time("started")?,"finished":time("finished")?,
            "note":text("note")?,"expiresAt":time("expires")?}),
                )
            },
        )
        .map_err(|_| STORAGE)?;
    Ok(q.page.output(
        total,
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| STORAGE)?,
    ))
}
