mod protocol;
mod tools;
use crate::{ai::context, Fault, STORAGE};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

type Result<T> = std::result::Result<T, Fault>;
const INVALID: Fault = (-32602, "参数无效，请核对工具参数或授权范围");
const DENIED: Fault = (-32501, "未获授权、授权已失效或项目不在授权范围");
const UNKNOWN: Fault = (-32601, "不支持此方法");
const NO_TOOL: Fault = (-32602, "未知工具或当前授权未开放该工具");

fn hash(s: &str) -> String {
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn record(
    db: &Connection,
    workspace: &str,
    client: Option<&str>,
    operation: &str,
    project: Option<&str>,
    outcome: &str,
) -> Result<()> {
    db.execute(
        "INSERT INTO mcp_audit(workspace,client,operation,project,outcome) VALUES(?,?,?,?,?)",
        params![workspace, client, operation, project, outcome],
    )
    .map_err(|_| STORAGE)?;
    Ok(())
}

pub fn manage(db: &mut Connection, workspace: &str, args: &Value) -> Result<Value> {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| STORAGE)?;
    let mut token = None;
    match args["action"].as_str() {
        Some("list") => {}
        Some("issue") if args["confirm"] == true => {
            let label = args["label"].as_str().ok_or(INVALID)?.trim();
            let projects = args["projects"].as_array().ok_or(INVALID)?;
            let deps = args["dependencies"].as_bool().ok_or(INVALID)?;
            let days = args["days"]
                .as_i64()
                .filter(|n| (1..=90).contains(n))
                .ok_or(INVALID)?;
            if label.is_empty()
                || label.chars().count() > 60
                || label.chars().any(char::is_control)
                || projects.is_empty()
                || projects.len() > 100
            {
                return Err(INVALID);
            }
            let id = Uuid::new_v4().to_string();
            let secret = format!(
                "firem_{}{}",
                Uuid::new_v4().simple(),
                Uuid::new_v4().simple()
            );
            tx.execute("INSERT INTO mcp_clients(id,workspace,label,digest,dependencies,expires) VALUES(?,?,?,?,?,unixepoch()+?)",
                params![id,workspace,label,hash(&secret),deps,days*86400]).map_err(|_|STORAGE)?;
            for p in projects {
                let project = p.as_str().ok_or(INVALID)?;
                let inserted = tx.execute(
                    "INSERT OR IGNORE INTO mcp_grants SELECT ?,id FROM projects WHERE id=? AND workspace=?",
                    [&id,project,workspace],
                ).map_err(|_|STORAGE)?;
                if inserted != 1 {
                    return Err(INVALID);
                }
                record(
                    &tx,
                    workspace,
                    Some(&id),
                    if deps {
                        "grant_diagnostics"
                    } else {
                        "grant_metadata"
                    },
                    Some(project),
                    "allowed",
                )?;
            }
            token = Some(secret);
        }
        Some("revokeProject") if args["confirm"] == true => {
            let client = args["clientId"].as_str().ok_or(INVALID)?;
            let project = args["id"].as_str().ok_or(INVALID)?;
            let removed=tx.execute("DELETE FROM mcp_grants WHERE client=?1 AND project=?2
                AND EXISTS(SELECT 1 FROM mcp_clients WHERE id=?1 AND workspace=?3 AND revoked IS NULL)
                AND EXISTS(SELECT 1 FROM projects WHERE id=?2 AND workspace=?3)",
                [client,project,workspace]).map_err(|_|STORAGE)?;
            if removed != 1 {
                return Err(INVALID);
            }
            record(
                &tx,
                workspace,
                Some(client),
                "revoke_project",
                Some(project),
                "allowed",
            )?;
            tx.commit().map_err(|_| STORAGE)?;
            return Ok(json!({"status":"revoked","clientId":client,"id":project}));
        }
        Some("revoke") if args["confirm"] == true => {
            let id = args["clientId"].as_str().ok_or(INVALID)?;
            let updated = tx.execute(
                "UPDATE mcp_clients SET revoked=unixepoch() WHERE workspace=? AND id=? AND revoked IS NULL",
                [workspace,id],
            ).map_err(|_|STORAGE)?;
            if updated != 1 {
                return Err(INVALID);
            }
            record(&tx, workspace, Some(id), "revoke", None, "allowed")?;
        }
        _ => return Err(INVALID),
    }
    tx.execute(
        "DELETE FROM mcp_audit WHERE workspace=? AND created<unixepoch()-7776000",
        [workspace],
    )
    .map_err(|_| STORAGE)?;
    let clients=tx.prepare("SELECT id,label,dependencies,expires,revoked,
        CASE WHEN revoked IS NOT NULL THEN 'revoked' WHEN expires<=unixepoch() THEN 'expired'
        WHEN NOT EXISTS(SELECT 1 FROM mcp_grants WHERE client=c.id) THEN 'empty' ELSE 'active' END,
        (SELECT json_group_array(project) FROM mcp_grants WHERE client=c.id)
        FROM mcp_clients c WHERE workspace=? ORDER BY rowid DESC").map_err(|_|STORAGE)?
        .query_map([workspace],|r|Ok(json!({
            "id":r.get::<_,String>(0)?,"label":r.get::<_,String>(1)?,"dependencies":r.get::<_,bool>(2)?,
            "expires":r.get::<_,i64>(3)?,"state":r.get::<_,String>(5)?,
            "projects":serde_json::from_str::<Value>(&r.get::<_,String>(6)?).map_err(|_|rusqlite::Error::InvalidQuery)?
        }))).map_err(|_|STORAGE)?.collect::<rusqlite::Result<Vec<_>>>().map_err(|_|STORAGE)?;
    let history=tx.prepare("SELECT client,operation,project,outcome,created FROM mcp_audit WHERE workspace=? ORDER BY id DESC LIMIT 100")
        .map_err(|_|STORAGE)?.query_map([workspace],|r|Ok(json!({
            "clientId":r.get::<_,Option<String>>(0)?,"operation":r.get::<_,String>(1)?,
            "project":r.get::<_,Option<String>>(2)?,"outcome":r.get::<_,String>(3)?,"created":r.get::<_,i64>(4)?
        }))).map_err(|_|STORAGE)?.collect::<rusqlite::Result<Vec<_>>>().map_err(|_|STORAGE)?;
    let exe = std::env::current_exe().map_err(|_| STORAGE)?;
    let data = Path::new(tx.path().ok_or(STORAGE)?)
        .parent()
        .ok_or(STORAGE)?
        .to_owned();
    tx.commit().map_err(|_| STORAGE)?;
    Ok(
        json!({"clients":clients,"history":history,"token":token,"command":exe,"args":[workspace,data,"mcp"]}),
    )
}

struct Server<'a> {
    workspace: &'a str,
    digest: String,
    index: Connection,
    audit: Connection,
}

impl Server<'_> {
    // Serialize the permission check and audit with revocation. Queries get only
    // the read-only connection. Don't return any result if its audit commit fails.
    fn request(&mut self, operation: &'static str, args: &Value) -> Result<Value> {
        let tx = self
            .audit
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| STORAGE)?;
        let grant:Option<(String,bool,bool)>=tx.query_row("SELECT id,dependencies,
            revoked IS NULL AND expires>unixepoch() AND EXISTS(SELECT 1 FROM mcp_grants WHERE client=c.id)
            FROM mcp_clients c WHERE workspace=? AND digest=?",
            [self.workspace,&self.digest],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(|_|STORAGE)?;
        let client = grant.as_ref().map(|g| g.0.as_str());
        let mut project = None;
        let result = (|| {
            let (id, deps, true) = grant.as_ref().ok_or(DENIED)? else {
                return Err(DENIED);
            };
            match operation {
                "initialize" | "ping" => return Ok(json!({})),
                "tools/list" => return Ok(tools::catalog(*deps)),
                "unknown_tool" => return Err(NO_TOOL),
                "unknown_method" => return Err(UNKNOWN),
                "invalid" => return Err(INVALID),
                _ => {}
            }
            if let Some(p) = args.get("projectId") {
                let p = p.as_str().ok_or(INVALID)?;
                let allowed: bool = self
                    .index
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM mcp_grants g JOIN projects p ON p.id=g.project
                    WHERE g.client=? AND p.workspace=? AND p.id=?)",
                        [id, self.workspace, p],
                        |r| r.get(0),
                    )
                    .map_err(|_| STORAGE)?;
                if !allowed {
                    return Err(DENIED);
                }
                project = Some(p);
            }
            tools::query(
                &self.index,
                self.workspace,
                id,
                *deps,
                operation,
                args,
                project,
            )
        })();
        let status = match &result {
            Ok(_) => "allowed",
            Err(STORAGE) => "failed",
            Err(INVALID) => "invalid",
            _ => "denied",
        };
        record(&tx, self.workspace, client, operation, project, status)?;
        tx.commit().map_err(|_| STORAGE)?;
        result
    }
}
pub fn run(
    data: &Path,
    workspace: &str,
    op: &Path,
    args: &[PathBuf],
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let path = data.join("firem.sqlite");
    let index = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    if index.pragma_query_value(None, "user_version", |r| r.get::<_, i32>(0))? != 9 {
        return Err("请先在对应版本的 FIREM 桌面端打开工作区并签发授权".into());
    }
    let audit = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let digest = hash(&std::env::var("FIREM_MCP_TOKEN").unwrap_or_default());
    let mut server = Server {
        workspace,
        digest,
        index,
        audit,
    };
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    if op == Path::new("mcp") && args.is_empty() {
        return Ok(protocol::serve(&mut server, &mut input, &mut out)?);
    }
    if let [name] = args {
        if op == Path::new("mcp-call") {
            let body = protocol::read(&mut input)?.unwrap_or_else(|| Ok(json!({})));
            let result = match body {
                Ok(a) => server.request(tools::name(name.to_str().unwrap_or("")), &a),
                Err(_) => server.request("invalid", &Value::Null),
            };
            return match result {
                Ok(value) => Ok(writeln!(out, "{value}")?),
                Err((_, message)) => Err(message.into()),
            };
        }
    }
    Err("用法 mcp 或 mcp-call 工具名（单行 JSON 参数从标准输入读取）".into())
}
