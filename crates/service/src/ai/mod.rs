pub(crate) mod context;
mod model;
mod settings;
use crate::{Fault, INVALID, STORAGE};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use settings::{Config, Settings};
use sha2::{Digest, Sha256};
use std::{io::Read, path::Path};
use uuid::Uuid;

type Result<T> = std::result::Result<T, Fault>;
const STALE: Fault = (
    -32400,
    "审批已失效，配置或上下文可能已变化，请刷新后重新预览",
);
const DENIED: Fault = (-32407, "当前项目或模型权限不足，未发送数据");
const LIMIT: Fault = (-32408, "已达到本项目过去 24 小时的模型请求限额");
fn field<'a>(args: &'a Value, k: &str) -> Result<&'a str> {
    args[k].as_str().ok_or(INVALID)
}
fn transaction(db: &Connection) -> Result<Transaction<'_>> {
    Transaction::new_unchecked(db, TransactionBehavior::Immediate).map_err(|_| STORAGE)
}
fn count(db: &Connection, id: &str) -> Result<u32> {
    db.query_row(
        "SELECT count(*) FROM ai_audit WHERE project=? AND sent>unixepoch()-86400",
        [id],
        |r| r.get(0),
    )
    .map_err(|_| STORAGE)
}
pub(crate) fn status(db: &Connection, id: &str) -> Result<Value> {
    let settings = Settings::read(db, id)?;
    let used = count(db, id)?;
    let pending:u64=db.query_row("SELECT count(*) FROM ai_audit WHERE project=? AND status='pending' AND created>=unixepoch()-600",[id],|r|r.get(0)).map_err(|_|STORAGE)?;
    let c = settings.config;
    Ok(
        json!({"provider":c.provider,"model":c.model,"level":c.level(),"dailyLimit":c.daily_limit,
        "used":used,"remaining":c.daily_limit.saturating_sub(used),"pending":pending}),
    )
}

fn info(db: &Connection, id: &str) -> Result<Value> {
    let mut value = Settings::read(db, id)?.public();
    value["used"] = json!(count(db, id)?);
    let mut stmt=db.prepare("SELECT recipient,model,level,source,status,tokens,created FROM ai_audit WHERE project=? ORDER BY rowid DESC LIMIT 20").map_err(|_|STORAGE)?;
    let rows=stmt.query_map([id],|r|Ok(json!({"endpoint":r.get::<_,String>(0)?,"model":r.get::<_,String>(1)?,"level":r.get::<_,u8>(2)?,"source":r.get::<_,bool>(3)?,"status":r.get::<_,String>(4)?,"tokens":r.get::<_,Option<i64>>(5)?,"created":r.get::<_,i64>(6)?}))).map_err(|_|STORAGE)?.collect::<rusqlite::Result<Vec<_>>>().map_err(|_|STORAGE)?;
    value["history"] = json!(rows);
    Ok(value)
}
pub fn handle(db: &Connection, root: &Path, id: &str, args: &Value) -> Result<Value> {
    let action = field(args, "action")?;
    let selection = &args["selection"];
    let mut plan_id = Uuid::new_v4().to_string();
    if action != "review" {
        db.execute_batch(
            "DELETE FROM ai_audit WHERE created<unixepoch()-7776000;
            UPDATE ai_audit SET status='expired' WHERE status='pending' AND created<unixepoch()-600;",
        )
        .map_err(|_| STORAGE)?;
    }
    match action {
        "get" => return info(db, id),
        "save" => {
            Settings::save(db, id, args)?;
            return info(db, id);
        }
        "local" => {
            return Ok(context::advice(
                &context::build(db, root, id, selection, 0)?,
                None,
            ))
        }
        "preview" => {}
        "review" => {
            plan_id = field(args, "planId")?.to_owned();
        }
        "decide" => {
            plan_id = field(args, "planId")?.to_string();
            if !args["approve"].as_bool().ok_or(INVALID)? {
                if db.execute("UPDATE ai_audit SET status='rejected' WHERE id=? AND project=? AND status='pending'",[&plan_id,id]).map_err(|_|STORAGE)?!=1{return Err(STALE)}
                return Ok(json!({"status":"rejected"}));
            }
        }
        _ => return Err(INVALID),
    }
    let tx = transaction(db)?;
    let settings = Settings::read(&tx, id)?;
    let c = &settings.config;
    let level = c.level();
    if level == 0 {
        return Err(DENIED);
    }
    let source = !selection["source"].is_null();
    if action == "decide" && source && args["approveSource"] != true {
        return Err(DENIED);
    }
    if count(&tx, id)? >= c.daily_limit {
        return Err(LIMIT);
    }
    let ctx = context::build(&tx, root, id, selection, level)?;
    let body = model::body(c, &ctx);
    let key = settings.key(id)?;
    if !key.is_empty() && body.to_string().contains(&key) {
        return Err((-32404, "上下文包含模型凭据，已阻止请求"));
    }
    let digest = format!(
        "{:x}",
        Sha256::digest(json!([id, settings.revision, c, selection, body]).to_string())
    );
    if matches!(action, "preview" | "review") {
        if action == "review" {
            let valid:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM ai_audit WHERE id=? AND project=? AND revision=? AND digest=? AND status='pending' AND created>=unixepoch()-600)",
            params![plan_id,id,settings.revision,digest],|r|r.get(0)).map_err(|_|STORAGE)?;
            if !valid {
                return Err(STALE);
            }
        } else {
            tx.execute("INSERT INTO ai_audit(id,project,revision,recipient,model,level,source,digest,status) VALUES(?,?,?,?,?,?,?,?,'pending')",
            params![plan_id,id,settings.revision,c.endpoint,c.model,level,source,digest]).map_err(|_|STORAGE)?;
        }
        let expires: i64 = tx
            .query_row(
                "SELECT created+600 FROM ai_audit WHERE id=?",
                [&plan_id],
                |r| r.get(0),
            )
            .map_err(|_| STORAGE)?;
        tx.commit().map_err(|_| STORAGE)?;
        return Ok(
            json!({"planId":plan_id,"expiresAt":expires,"body":body,"context":ctx,"source":source,"level":level,"endpoint":c.endpoint,"model":c.model,"maxTokens":c.max_tokens}),
        );
    }
    if tx.execute("UPDATE ai_audit SET status='sending',sent=unixepoch() WHERE id=? AND project=? AND revision=? AND digest=? AND status='pending' AND created>=unixepoch()-600",params![plan_id,id,settings.revision,digest]).map_err(|_|STORAGE)?!=1{
        tx.execute("UPDATE ai_audit SET status='expired' WHERE id=? AND project=? AND status='pending'",[&plan_id,id]).map_err(|_|STORAGE)?;
        tx.commit().map_err(|_|STORAGE)?;
        return Err(STALE)
    }

    tx.commit().map_err(|_| STORAGE)?;
    let result = model::ask(c, &key, &body.to_string(), &ctx);
    let tokens = result.as_ref().ok().and_then(|r| r.1);
    db.execute(
        "UPDATE ai_audit SET status=?,tokens=? WHERE id=?",
        params![
            if result.is_ok() { "done" } else { "failed" },
            tokens,
            plan_id
        ],
    )
    .map_err(|_| STORAGE)?;
    let (mut answer, _) = result?;
    answer["tokens"] = json!(tokens);
    Ok(answer)
}
