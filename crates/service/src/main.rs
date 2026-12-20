mod ai;
mod automation;
mod changes;
mod environments;
mod everything;
mod library;
mod maintenance;
mod management;
mod mcp;
mod queries;
mod updates;
use firem_core::{scan_report, Component};
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    io::{self, BufRead},
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    directory: String,
    project: String,
}

type Fault = (i32, &'static str);
const INVALID: Fault = (-32602, "参数无效，请检查所选组件和分组");
const STORAGE: Fault = (-32002, "索引操作失败，请检查数据目录和磁盘空间");

fn save(db: &mut Connection, root: &str, items: Vec<(String, Component)>) -> rusqlite::Result<()> {
    let tx = db.transaction()?;
    let imported = items.iter().map(|(_, c)| c.directory.clone()).collect();
    for (project, c) in items {
        tx.execute(
            "INSERT INTO projects(id,workspace,directory) VALUES(?1,?2,?3)
                    ON CONFLICT(workspace,directory) DO NOTHING",
            params![Uuid::new_v4().to_string(), root, project],
        )?;
        let id: String = tx.query_row(
            "SELECT id FROM projects WHERE workspace=?1 AND directory=?2",
            params![root, project],
            |row| row.get(0),
        )?;
        tx.execute(
            "DELETE FROM components WHERE directory=?1 AND project_id IN
                    (SELECT id FROM projects WHERE workspace=?2)",
            params![c.directory, root],
        )?;
        tx.execute(
            "INSERT INTO components(project_id,directory,evidence) VALUES(?1,?2,?3)",
            params![id, c.directory, json!(c.evidence).to_string()],
        )?;
    }
    tx.execute(
        "DELETE FROM projects WHERE workspace=?1 AND NOT EXISTS
        (SELECT 1 FROM components WHERE project_id=projects.id)",
        [root],
    )?;
    automation::on_import(&tx, root, &imported).map_err(|_| rusqlite::Error::InvalidQuery)?;
    tx.commit()
}

fn list(db: &Connection, root: &str, id: Option<&str>) -> rusqlite::Result<Value> {
    let mut stmt = db.prepare(
        "SELECT p.id,p.directory,c.directory,c.evidence,c.checked_at,p.tags,p.favorite,EXISTS(SELECT 1 FROM sleeping WHERE project=p.id)
        FROM projects p JOIN components c ON c.project_id=p.id
        WHERE p.workspace=?1 AND (?2 IS NULL OR p.id=?2) ORDER BY p.directory,c.directory",
    )?;
    let rows = stmt
        .query_map(params![root,id], |r| {
            let tags: Vec<String> = serde_json::from_str(&r.get::<_,String>(5)?).map_err(|_|rusqlite::Error::InvalidQuery)?;
            let raw = r.get::<_, String>(3)?;
            let evidence: Value =
                serde_json::from_str(&raw).map_err(|_| rusqlite::Error::InvalidQuery)?;
            Ok(
                json!({"sleeping":r.get::<_,bool>(7)?,"tags":tags,"favorite":r.get::<_,bool>(6)?,"id":r.get::<_,String>(0)?,"project":r.get::<_,String>(1)?,
            "directory":r.get::<_,String>(2)?,"evidence":evidence,"checkedAt":r.get::<_,i64>(4)?}),
            )
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let tray:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM automation WHERE workspace=? AND json_extract(settings,'$.mode')='tray')",[root],|r|r.get(0))?;
    Ok(json!({"cached":true,"components":rows,"trayWorker":tray}))
}

fn call(db: &mut Connection, root: &Path, method: &str, args: &Value) -> Result<Value, Fault> {
    let key = root.to_str().ok_or(INVALID)?;
    let discover =
        || scan_report(root).map_err(|_| (-32001, "扫描失败，请检查工作区路径和读取权限"));
    match method {
        "v1.ai" | "v1.snapshot" | "v1.preview" | "v1.decide" | "v1.history" | "v1.restore"
        | "v1.update" | "v1.remove" | "v1.inspect" | "v1.dependencies" | "v1.open" => {
            let mut result = management::handle(db, root, method, args)?;
            if args["summaryOnly"] == true {
                if method == "v1.inspect" {
                    queries::compact(&mut result);
                } else if matches!(method, "v1.decide" | "v1.restore")
                    && result.get("inspection").is_some()
                {
                    let report = &mut result["inspection"];
                    queries::compact(report);
                }
            }
            Ok(result)
        }
        "v1.maintenance" => maintenance::handle(db, root, args),
        "v1.automation" => automation::manage(db, root, args),
        "v1.mcp" => mcp::manage(db, key, args),
        "v1.resources" => changes::snapshots::resources::handle(db, root, args),
        "v1.scan" => everything::scan(root, args),
        "v1.workspaceStatus"
        | "v1.accessLog"
        | "v1.activity"
        | "v1.projectSearch"
        | "v1.dependencySearch"
        | "v1.environmentSummary"
        | "v1.diagnostics"
        | "v1.dependencyPath" => queries::handle(db, key, method, args),
        "v1.library" => library::summaries(db, key).map_err(|_| STORAGE),
        "v1.groups" => library::groups(db, key).map_err(|_| STORAGE),
        "v1.members" => {
            list(db, key, Some(args["id"].as_str().ok_or(INVALID)?)).map_err(|_| STORAGE)
        }
        "v1.list" => list(db, key, None).map_err(|_| STORAGE),
        "v1.import" => {
            let choices: Vec<Selection> =
                serde_json::from_value(args["components"].clone()).map_err(|_| INVALID)?;
            if choices.is_empty() {
                return Err(INVALID);
            }
            let mut available: HashMap<_, _> = discover()?
                .0
                .into_iter()
                .map(|c| (c.directory.clone(), c))
                .collect();
            let groups: HashSet<_> = available
                .values()
                .flat_map(|c| [c.project.clone(), c.directory.clone()])
                .collect();
            let mut items = Vec::new();
            for s in choices {
                let c = available
                    .remove(&s.directory)
                    .ok_or((-32003, "组件已失效或重复，请重新扫描"))?;
                if !groups.contains(&s.project)
                    || !(s.project == "."
                        || s.directory == s.project
                        || s.directory.starts_with(&format!("{}/", s.project)))
                {
                    return Err(INVALID);
                }
                let sleeping:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM sleeping s JOIN projects p ON p.id=s.project WHERE p.workspace=? AND (s.directory=? OR p.directory=?))",params![key,s.directory,s.project],|r|r.get(0)).map_err(|_|STORAGE)?;
                if sleeping {
                    return Err((-32301, "重新导入前请先在资源中心唤醒项目"));
                }
                items.push((s.project, c));
            }
            let count = items.len();
            save(db, key, items).map_err(|_| STORAGE)?;
            Ok(json!({"imported":count}))
        }
        _ => Err((-32601, "未知方法")),
    }
}

fn reply(db: &mut Connection, root: &Path, line: &str) -> Option<Value> {
    let mut id = Value::Null;
    let mut notify = false;
    let result = (|| {
        let req: Value = serde_json::from_str(line).map_err(|_| (-32700, "JSON 解析失败"))?;
        if req["jsonrpc"] != "2.0"
            || !req["method"].is_string()
            || !matches!(req["id"], Value::Null | Value::String(_) | Value::Number(_))
        {
            return Err((-32600, "请求格式无效"));
        }
        notify = req.get("id").is_none();
        id = req["id"].clone();
        if req.get("params").is_some_and(|p| !p.is_object()) {
            return Err(INVALID);
        }
        call(db, root, req["method"].as_str().unwrap(), &req["params"])
    })();
    if notify {
        return None;
    }
    Some(match result {
        Ok(v) => json!({"jsonrpc":"2.0","id":id,"result":v}),
        Err((code, message)) => {
            json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
        }
    })
}

fn initialize(db: &mut Connection, data: &Path) -> Result<(), Box<dyn std::error::Error>> {
    use rusqlite::{ErrorCode, OpenFlags, TransactionBehavior};
    use std::time::{Duration, Instant};
    const SCHEMA: i32 = 9;
    let timeout = Duration::from_secs(5);
    db.busy_timeout(timeout)?;
    let version: i32 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if !(0..=SCHEMA).contains(&version) {
        return Err("索引版本不受支持，请检查 FIREM 版本".into());
    }
    // SQLite may return BUSY immediately when two connections switch journal modes.
    let start = Instant::now();
    loop {
        match db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;") {
            Err(e)
                if e.sqlite_error_code() == Some(ErrorCode::DatabaseBusy)
                    && start.elapsed() < timeout =>
            {
                std::thread::sleep(Duration::from_millis(25));
            }
            result => {
                result?;
                break;
            }
        }
    }
    if version == SCHEMA {
        return Ok(());
    }
    // Other processes may have finished migrating while this writer waited.
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: i32 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version == SCHEMA {
        return Ok(());
    }
    if !(0..SCHEMA).contains(&version) {
        return Err("索引版本不受支持".into());
    }
    if version > 0 {
        // VACUUM requires its own connection. Keep the writer reservation until commit.
        let reader = Connection::open_with_flags(
            data.join("firem.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let backup = data.join(format!("firem-v{version}-{}.sqlite", Uuid::new_v4()));
        reader.execute("VACUUM INTO ?1", [backup.to_str().ok_or("备份路径无效")?])?;
    }
    if version == 0 {
        tx.execute_batch(include_str!("001.sql"))?;
    }
    if version < 2 {
        tx.execute_batch(include_str!("002.sql"))?;
    }
    if version < 3 {
        tx.execute_batch(include_str!("003.sql"))?;
    }
    if version < 4 {
        tx.execute_batch(include_str!("004.sql"))?;
    }
    if version < 5 {
        tx.execute_batch(include_str!("005.sql"))?;
    }
    if version < 6 {
        tx.execute_batch(include_str!("006.sql"))?;
    }
    if version < 7 {
        tx.execute_batch(include_str!("007.sql"))?;
    }
    if version < 8 {
        tx.execute_batch(include_str!("008.sql"))?;
    }
    tx.execute_batch(include_str!("009.sql"))?;
    tx.commit()?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let paths = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    let [workspace, data, command @ ..] = paths.as_slice() else {
        return Err("用法 firem-service <工作区> <现有数据目录> [status | list | search 关键词 | uses 依赖名 | inspect 项目UUID | dependencies 项目UUID | mcp | mcp-call 工具名 | worker | service | service-check]".into());
    };
    let root = workspace.canonicalize()?;
    let data = data.canonicalize()?;
    if !root.is_dir() || !data.is_dir() || data.starts_with(&root) {
        return Err("请指定工作区以外的独立数据目录".into());
    }
    if let [op, rest @ ..] = command {
        if op == Path::new("mcp") || op == Path::new("mcp-call") {
            return mcp::run(&data, root.to_str().ok_or("工作区路径编码无效")?, op, rest);
        }
    }
    // A client supplied with an MCP credential must never fall back to the owner RPC loop.
    if std::env::var_os("FIREM_MCP_TOKEN").is_some() {
        return Err("请在客户端配置中明确指定 mcp 或 mcp-call 模式".into());
    }
    if let [op] = command {
        #[cfg(windows)]
        if op == Path::new("service-check") {
            let report = automation::service::preflight(&root, &data);
            println!("{report}");
            if report["ready"] != true {
                std::process::exit(2)
            }
            return Ok(());
        }
        if op == Path::new("worker") || op == Path::new("service") {
            return automation::start(&root, &data, op == Path::new("service"));
        }
    }
    let mut db = Connection::open(data.join("firem.sqlite"))?;
    initialize(&mut db, &data)?;
    if !command.is_empty() {
        let (method, params) = match command {
            [op] if op == Path::new("status") => ("v1.workspaceStatus",json!({})),
            [op] if op == Path::new("list") => ("v1.list", json!({})),
            [op, q] if op == Path::new("search") => ("v1.projectSearch",json!({"query":q})),
            [op, q] if op == Path::new("uses") => ("v1.dependencySearch",json!({"filter":{"name":q}})),
            [op, id] if op == Path::new("inspect") || op == Path::new("dependencies") => {
                let method = if op == Path::new("inspect") {
                    "v1.inspect"
                } else {
                    "v1.dependencies"
                };
                (method, json!({"id":id}))
            }
            _ => {
                return Err(
                    "支持 status、list、search 关键词、uses 依赖名、inspect 项目UUID、dependencies 项目UUID、mcp、mcp-call 工具名"
                        .into(),
                )
            }
        };
        match call(&mut db, &root, method, &params) {
            Ok(value) => println!("{value}"),
            Err((code, message)) => {
                println!("{}", json!({"error":{"code":code,"message":message}}));
                std::process::exit(1)
            }
        }
        return Ok(());
    }
    for line in io::stdin().lock().lines() {
        if let Some(response) = reply(&mut db, &root, &line?) {
            println!("{response}")
        }
    }
    Ok(())
}
