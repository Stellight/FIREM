//! Owner-only projections. Never select credentials, grant digests, request bodies or source.
use super::*;
use crate::{ai, automation, maintenance};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scope {
    id: Option<String>,
}

pub(super) fn status(db: &Connection, ws: &str, q: Scope) -> Result<Value> {
    let ai = if let Some(id) = q.id.as_deref() {
        require_project(db, ws, id)?;
        ai::status(db, id)?
    } else {
        Value::Null
    };
    let (active, diagnostics): (u64, u64) = db
        .query_row(
            "SELECT count(*),count(*) FILTER (WHERE c.dependencies=1) FROM mcp_clients c
         WHERE c.workspace=?1 AND c.revoked IS NULL AND c.expires>unixepoch()
         AND EXISTS (SELECT 1 FROM mcp_grants g JOIN projects p ON p.id=g.project
             WHERE g.client=c.id AND p.workspace=?1 AND (?2 IS NULL OR g.project=?2))",
            params![ws, q.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| STORAGE)?;
    Ok(
        json!({"id":q.id,"ai":ai,"mcp":{"active":active,"diagnostics":diagnostics},
        "maintenance":maintenance::status(db,ws)?,"background":automation::status(db,ws)?}),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Log {
    id: Option<String>,
    kind: String,
    status: Option<String>,
    client_id: Option<String>,
    #[serde(default)]
    page: Page,
}

pub(super) fn log(db: &Connection, ws: &str, q: Log) -> Result<Value> {
    let size = q.page.size()?;
    if let Some(id) = q.id.as_deref() {
        require_project(db, ws, id)?;
    }
    if q.status.as_deref().is_some_and(|s| !nonempty(s))
        || q.client_id.as_deref().is_some_and(|s| !nonempty(s))
    {
        return Err(BAD);
    }
    // Only MCP audit permits a workspace-wide view, including unattributed denials.
    let (source,fields)=match q.kind.as_str(){
        "ai" if q.id.is_some() && q.client_id.is_none()=>(
            "SELECT a.rowid seq,a.created,a.id plan,a.model,a.source,a.level,a.tokens,a.sent,
             CASE WHEN a.status='pending' AND a.created+600<?3 THEN 'expired' ELSE a.status END state
             FROM ai_audit a JOIN projects p ON p.id=a.project WHERE p.workspace=?1 AND p.id=?2
             AND a.created>=?3-7776000 AND ?4 IS NULL",
            "'planId',plan,'model',model,'source',json(CASE WHEN source THEN 'true' ELSE 'false' END),
             'level',level,'tokens',tokens,'sent',sent,'expiresAt',created+600"),
        "grants" if q.id.is_some()=>(
            "SELECT c.rowid seq,c.created,c.id client,c.label,c.dependencies,c.expires,
             CASE WHEN c.revoked IS NOT NULL THEN 'revoked' WHEN c.expires<=?3 THEN 'expired' ELSE 'active' END state
             FROM mcp_clients c JOIN mcp_grants g ON g.client=c.id
             WHERE c.workspace=?1 AND g.project=?2 AND (?4 IS NULL OR c.id=?4)",
            "'clientId',client,'label',label,'dependencies',json(CASE WHEN dependencies THEN 'true' ELSE 'false' END),'expiresAt',expires"),
        "mcp"=>(
            "SELECT a.id seq,a.created,a.client,c.label,a.project,a.operation,a.outcome state
             FROM mcp_audit a LEFT JOIN mcp_clients c ON c.id=a.client AND c.workspace=a.workspace
             WHERE a.workspace=?1 AND (?2 IS NULL OR a.project=?2) AND a.created<=?3 AND (?4 IS NULL OR a.client=?4)",
            "'clientId',client,'label',label,'id',project,'operation',operation"),
        _=>return Err(BAD)
    };
    let now: i64 = db
        .query_row("SELECT unixepoch()", [], |r| r.get(0))
        .map_err(|_| STORAGE)?;
    let from = format!("FROM ({source}) WHERE (?5 IS NULL OR state=?5)");
    let total = db
        .query_row(
            &format!("SELECT count(*) {from}"),
            params![ws, q.id, now, q.client_id, q.status],
            |r| r.get(0),
        )
        .map_err(|_| STORAGE)?;
    let mut stmt = db
        .prepare(&format!(
            "SELECT json_object('created',created,'status',state,{fields}) {from}
        ORDER BY created DESC,seq DESC LIMIT ?6 OFFSET ?7"
        ))
        .map_err(|_| STORAGE)?;
    let rows = stmt
        .query_map(
            params![ws, q.id, now, q.client_id, q.status, size, q.page.offset],
            |r| r.get::<_, String>(0),
        )
        .map_err(|_| STORAGE)?;
    let items = rows
        .map(|row| decode(row.map_err(|_| STORAGE)?))
        .collect::<Result<Vec<_>>>()?;
    Ok(q.page.output(total, items))
}
