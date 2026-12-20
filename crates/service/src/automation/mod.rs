mod jobs;
#[cfg(windows)]
pub(crate) mod service;
mod worker;
use crate::{Fault, STORAGE};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

type Result<T> = std::result::Result<T, Fault>;
const BAD: Fault = (-32602, "请检查运行模式、规则名称、项目范围、触发条件和间隔");
const STALE: Fault = (-32711, "规则或任务已变化，请刷新后重试");
const BUSY: Fault = (-32712, "已有工作进程，请等待模式切换完成");
const PATH: Fault = (-32713, "组件已移除、目录不可用或已重定向");
const ASLEEP: Fault = (-32714, "项目正在休眠，已跳过");
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn uuid() -> String {
    Uuid::new_v4().to_string()
}
fn field<'a>(args: &'a Value, k: &str) -> Result<&'a str> {
    args[k].as_str().ok_or(BAD)
}
fn key(root: &Path) -> Result<&str> {
    root.to_str().ok_or(PATH)
}
fn transaction(db: &Connection) -> Result<rusqlite::Transaction<'_>> {
    rusqlite::Transaction::new_unchecked(db, TransactionBehavior::Immediate).map_err(|_| STORAGE)
}
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
struct Rule {
    id: String,
    name: String,
    enabled: bool,
    trigger: String,
    action: String,
    target: String,
    minutes: u32,
    threshold: u32,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    mode: String,
    debounce: u64,
    rules: Vec<Rule>,
}
impl Default for Settings {
    fn default() -> Self {
        let rules = [
            ("启动时核对索引", "startup", "index", 1440, 1),
            ("依赖变化时更新", "change", "index", 1440, 1),
            ("每日环境诊断", "timer", "diagnose", 1440, 1),
            ("每周盘点与缓存提醒", "timer", "inventory", 10080, 10240),
            ("闲置项目休眠提醒", "timer", "idle", 1440, 60),
        ]
        .into_iter()
        .map(|(name, trigger, action, minutes, threshold)| Rule {
            id: uuid(),
            name: name.into(),
            trigger: trigger.into(),
            action: action.into(),
            enabled: true,
            target: "*".into(),
            minutes,
            threshold,
        })
        .collect();
        Self {
            mode: "manual".into(),
            debounce: 600,
            rules,
        }
    }
}
impl Settings {
    fn validate(&self, db: &Connection, workspace: &str, old: &Self) -> Result<()> {
        if !matches!(self.mode.as_str(), "manual" | "tray" | "service")
            || !(200..=10000).contains(&self.debounce)
            || self.rules.len() > 40
        {
            return Err(BAD);
        }
        let mut ids = HashSet::new();
        for r in &self.rules {
            if Uuid::parse_str(&r.id).is_err()
                || !ids.insert(&r.id)
                || r.name.trim().is_empty()
                || r.name.chars().count() > 60
                || r.name.chars().any(char::is_control)
                || !matches!(r.trigger.as_str(), "startup" | "change" | "timer")
                || !matches!(
                    r.action.as_str(),
                    "index" | "diagnose" | "inventory" | "idle"
                )
                || !(1..=43200).contains(&r.minutes)
                || !(1..=1048576).contains(&r.threshold)
                || r.action == "inventory" && r.target != "*"
                || matches!(r.action.as_str(), "inventory" | "idle") && r.trigger == "change"
                || r.action == "idle" && r.threshold > 3650
            {
                return Err(BAD);
            }
            if !matches!(r.target.as_str(), "*" | "favorites")
                && !old.rules.iter().any(|o| o.target == r.target)
            {
                let valid: bool = db
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM projects WHERE workspace=? AND id=?)",
                        [workspace, &r.target],
                        |row| row.get(0),
                    )
                    .map_err(|_| STORAGE)?;
                if !valid {
                    return Err(BAD);
                }
            }
        }
        Ok(())
    }
}

fn read(db: &Connection, ws: &str) -> Result<(String, Settings)> {
    let (rev, raw): (String, String) = db
        .query_row(
            "SELECT revision,settings FROM automation WHERE workspace=?",
            [ws],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| STORAGE)?;
    Ok((rev, serde_json::from_str(&raw).map_err(|_| STORAGE)?))
}
fn save(db: &Connection, ws: &str, args: &Value) -> Result<()> {
    let tx = transaction(db)?;
    let (rev, old) = read(&tx, ws)?;
    if rev != field(args, "revision")? {
        return Err(STALE);
    }
    let next: Settings = serde_json::from_value(args["settings"].clone()).map_err(|_| BAD)?;
    next.validate(&tx, ws, &old)?;
    for rule in &old.rules {
        if !next.rules.contains(rule) || old.mode != next.mode {
            tx.execute("UPDATE jobs SET state='cancelled',finished=unixepoch(),note='规则或模式已修改' WHERE workspace=? AND rule=? AND state='queued'",[ws,&rule.id]).map_err(|_|STORAGE)?;
            if !next.rules.contains(rule) {
                tx.execute(
                    "DELETE FROM schedules WHERE workspace=? AND rule=?",
                    [ws, &rule.id],
                )
                .map_err(|_| STORAGE)?;
            }
        }
    }
    for rule in next
        .rules
        .iter()
        .filter(|r| r.enabled && r.trigger == "timer")
    {
        tx.execute(
            "INSERT OR IGNORE INTO schedules VALUES(?,?,unixepoch()+?)",
            params![ws, rule.id, rule.minutes * 60],
        )
        .map_err(|_| STORAGE)?;
    }
    tx.execute(
        "UPDATE automation SET settings=?,revision=?,warning=NULL WHERE workspace=?",
        params![json!(next).to_string(), uuid(), ws],
    )
    .map_err(|_| STORAGE)?;
    tx.commit().map_err(|_| STORAGE)
}

fn report(db: &Connection, ws: &str) -> Result<Value> {
    let (rev, settings) = read(db, ws)?;
    let status=db.query_row("SELECT worker,heartbeat,watching,warning FROM automation WHERE workspace=?",[ws],|r|{
        let beat=r.get::<_,Option<u64>>(1)?;
        Ok(json!({"worker":r.get::<_,Option<String>>(0)?,"heartbeat":beat,"online":beat.is_some_and(|t|t+15>=now()),"watching":r.get::<_,bool>(2)?,"warning":r.get::<_,Option<String>>(3)?}))
    }).map_err(|_|STORAGE)?;
    let mut due = json!({});
    let mut stmt = db
        .prepare("SELECT rule,due FROM schedules WHERE workspace=?")
        .map_err(|_| STORAGE)?;
    let mut rows = stmt.query([ws]).map_err(|_| STORAGE)?;
    while let Some(row) = rows.next().map_err(|_| STORAGE)? {
        due[row.get::<_, String>(0).map_err(|_| STORAGE)?] =
            json!(row.get::<_, i64>(1).map_err(|_| STORAGE)?);
    }
    let mut stmt=db.prepare("SELECT id,rule,label,project,directory,trigger_kind,state,created,finished,note FROM jobs WHERE workspace=?
        ORDER BY CASE state WHEN 'running' THEN 0 WHEN 'queued' THEN 1 ELSE 2 END,id DESC LIMIT 100").map_err(|_|STORAGE)?;
    let jobs=stmt.query_map([ws],|r|Ok(json!({
        "id":r.get::<_,i64>(0)?,"rule":r.get::<_,String>(1)?,"label":r.get::<_,String>(2)?,
        "project":r.get::<_,String>(3)?,"directory":r.get::<_,String>(4)?,"trigger":r.get::<_,String>(5)?,
        "state":r.get::<_,String>(6)?,"created":r.get::<_,i64>(7)?,"finished":r.get::<_,Option<i64>>(8)?,"note":r.get::<_,Option<String>>(9)?
    }))).map_err(|_|STORAGE)?.collect::<rusqlite::Result<Vec<_>>>().map_err(|_|STORAGE)?;
    let pending: i64 = db
        .query_row(
            "SELECT count(*) FROM jobs WHERE workspace=? AND state IN ('queued','running')",
            [ws],
            |r| r.get(0),
        )
        .map_err(|_| STORAGE)?;
    Ok(
        json!({"revision":rev,"settings":settings,"status":status,"due":due,"jobs":jobs,"pending":pending}),
    )
}

pub(crate) fn on_import(db: &Connection, ws: &str, imported: &HashSet<String>) -> Result<()> {
    let configured: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM automation WHERE workspace=?)",
            [ws],
            |r| r.get(0),
        )
        .map_err(|_| STORAGE)?;
    if !configured {
        return Ok(());
    }
    let (_, settings) = read(db, ws)?;
    if settings.mode != "manual" {
        for rule in settings
            .rules
            .iter()
            .filter(|r| r.enabled && r.trigger == "change")
        {
            jobs::enqueue(db, ws, rule, "import", Some(imported))?;
        }
    }
    Ok(())
}

fn init(db: &Connection, ws: &str) -> Result<()> {
    let exists: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM automation WHERE workspace=?)",
            [ws],
            |r| r.get(0),
        )
        .map_err(|_| STORAGE)?;
    if exists {
        return Ok(());
    }
    let tx = transaction(db)?;
    let settings = Settings::default();
    let added = tx
        .execute(
            "INSERT OR IGNORE INTO automation(workspace,revision,settings) VALUES(?,?,?)",
            params![ws, uuid(), json!(settings).to_string()],
        )
        .map_err(|_| STORAGE)?;
    if added > 0 {
        for r in settings.rules.iter().filter(|r| r.trigger == "timer") {
            tx.execute(
                "INSERT INTO schedules VALUES(?,?,unixepoch()+?)",
                params![ws, r.id, r.minutes * 60],
            )
            .map_err(|_| STORAGE)?;
        }
    }
    tx.commit().map_err(|_| STORAGE)
}

// Read-only status must not initialize defaults, acquire a worker lock, or recover jobs.
pub(crate) fn status(db: &Connection, ws: &str) -> Result<Value> {
    let row = db
        .query_row(
            "SELECT json_extract(settings,'$.mode'),worker,heartbeat,watching,warning
        FROM automation WHERE workspace=?",
            [ws],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<u64>>(2)?,
                    r.get::<_, bool>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            },
        )
        .optional()
        .map_err(|_| STORAGE)?;
    let configured = row.is_some();
    let (mode, worker, beat, watching, warning) =
        row.unwrap_or(("manual".into(), None, None, false, None));
    let age = beat.map(|t| now().saturating_sub(t));
    let online = worker.is_some() && age.is_some_and(|s| s <= 15);
    let state = if online && worker.as_ref() != Some(&mode) {
        "switching"
    } else if online {
        "online"
    } else if mode == "manual" {
        "manual"
    } else if beat.is_some() {
        "stale"
    } else {
        "offline"
    };
    let (queued,running,failed):(u64,u64,u64)=db.query_row("SELECT count(*) FILTER(WHERE state='queued'),
        count(*) FILTER(WHERE state='running'),count(*) FILTER(WHERE state IN ('failed','interrupted'))
        FROM jobs WHERE workspace=?",[ws],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(|_|STORAGE)?;
    let next:Option<i64>=db.query_row("SELECT min(s.due) FROM schedules s JOIN automation a ON s.workspace=a.workspace,
        json_each(a.settings,'$.rules') r WHERE s.workspace=? AND json_extract(r.value,'$.id')=s.rule
        AND json_extract(r.value,'$.enabled')=1 AND a.settings->>'$.mode'!='manual'",[ws],|r|r.get(0)).map_err(|_|STORAGE)?;
    Ok(
        json!({"configured":configured,"mode":mode,"worker":worker,"online":online,"state":state,
        "heartbeat":beat,"ageSeconds":age,"watching":online && watching,"warning":warning,
        "queued":queued,"running":running,"failed":failed,"nextDue":next}),
    )
}

pub fn manage(db: &Connection, root: &Path, args: &Value) -> Result<Value> {
    let ws = key(root)?;
    if args["action"] == "status" {
        let tx = db.unchecked_transaction().map_err(|_| STORAGE)?;
        return status(&tx, ws);
    }
    init(db, ws)?;
    let (rev, settings) = read(db, ws)?;
    if settings.mode == "manual" {
        if let Ok(_guard) = worker::lock(db, ws) {
            worker::recover(db, ws)?;
        }
    }
    match field(args, "action")? {
        "list" => {}
        "save" => save(db, ws, args)?,
        "cancel" => {
            let project = args.get("id").map(|_| field(args, "id")).transpose()?;
            let rule = args
                .get("ruleId")
                .map(|_| field(args, "ruleId"))
                .transpose()?;
            let changed = db
                .execute(
                    "UPDATE jobs SET state='cancelled',finished=unixepoch()
                 WHERE workspace=?1 AND id=?2 AND state='queued'
                   AND (?3 IS NULL OR project=?3) AND (?4 IS NULL OR rule=?4)",
                    params![ws, args["jobId"].as_i64().ok_or(BAD)?, project, rule],
                )
                .map_err(|_| STORAGE)?;
            if changed != 1 {
                return Err(STALE);
            }
        }
        "run" | "retry" => {
            if field(args, "revision")? != rev {
                return Err(STALE);
            }
            let r = settings
                .rules
                .iter()
                .find(|r| r.id == args["ruleId"] && r.enabled)
                .ok_or(BAD)?;
            let _guard = if settings.mode == "manual" {
                Some(worker::lock(db, ws)?)
            } else {
                None
            };
            let tx = transaction(db)?;
            if read(&tx, ws)?.0 != rev {
                return Err(STALE);
            }
            if args["action"] == "retry" {
                let added=tx.execute(
                    "INSERT OR IGNORE INTO jobs(workspace,rule,label,project,directory,trigger_kind)
                     SELECT workspace,rule,?,project,directory,'retry' FROM jobs
                     WHERE workspace=? AND rule=? AND id=? AND state IN ('failed','interrupted')
                     AND ((?5='inventory' AND project='') OR (?5!='inventory' AND EXISTS (
                        SELECT 1 FROM projects p JOIN components c ON c.project_id=p.id
                        WHERE p.workspace=?2 AND p.id=jobs.project AND c.directory=jobs.directory
                        AND (?6='*' OR ?6=p.id OR (?6='favorites' AND p.favorite=1))
                        AND NOT EXISTS(SELECT 1 FROM sleeping WHERE project=p.id))))",
                    params![r.name,ws,r.id,args["jobId"].as_i64().ok_or(BAD)?,r.action,r.target],
                ).map_err(|_|STORAGE)?;
                if added != 1 {
                    return Err(STALE);
                }
            } else {
                jobs::enqueue(&tx, ws, r, "manual", None)?;
            }
            tx.commit().map_err(|_| STORAGE)?;
            if settings.mode == "manual" {
                while jobs::step(db, root, "manual")? {}
            }
        }
        _ => return Err(BAD),
    }
    report(db, ws)
}
pub fn start(
    root: &Path,
    data: &Path,
    system: bool,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    if system {
        #[cfg(windows)]
        return service::start(root, data);
        #[cfg(not(windows))]
        return Err("仅支持 Windows 服务".into());
    }
    worker::tray(root, data).map_err(|(_, msg)| msg.into())
}

pub(crate) fn portable(raw: &str) -> Result<Value> {
    let mut settings: Settings = serde_json::from_str(raw).map_err(|_| BAD)?;
    settings.mode = "manual".into();
    for rule in &mut settings.rules {
        rule.enabled = false;
    }
    Ok(json!(settings))
}

pub(crate) fn restore_settings(
    db: &Connection,
    ws: &str,
    value: Value,
    ids: &std::collections::HashMap<String, String>,
) -> Result<()> {
    let mut settings: Settings = serde_json::from_value(value).map_err(|_| BAD)?;
    settings.mode = "manual".into();
    for rule in &mut settings.rules {
        rule.enabled = false;
        rule.id = uuid();
        if !matches!(rule.target.as_str(), "*" | "favorites") {
            rule.target = ids.get(&rule.target).ok_or(BAD)?.clone();
        }
    }
    settings.validate(db, ws, &Settings::default())?;
    if db
        .execute(
            "INSERT OR IGNORE INTO automation(workspace,revision,settings) VALUES(?,?,?)",
            params![ws, uuid(), json!(settings).to_string()],
        )
        .map_err(|_| STORAGE)?
        == 0
    {
        return Err((-32807, "目标已有自动化配置，请取消导入规则以保留现有设置"));
    }
    Ok(())
}
