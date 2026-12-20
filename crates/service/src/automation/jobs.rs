use super::*;
use crate::{
    changes::snapshots::{self, resources},
    environments,
    management::local,
};
use sha2::{Digest, Sha256};
use std::io::Read;

pub(super) fn enqueue(
    db: &Connection,
    ws: &str,
    r: &Rule,
    reason: &str,
    dirty: Option<&HashSet<String>>,
) -> Result<()> {
    let mut insert=db.prepare("INSERT OR IGNORE INTO jobs(workspace,rule,label,project,directory,trigger_kind) VALUES(?,?,?,?,?,?)").map_err(|_|STORAGE)?;
    if r.action == "inventory" {
        insert
            .execute([ws, &r.id, &r.name, "", "", reason])
            .map_err(|_| STORAGE)?;
        return Ok(());
    }
    let mut stmt = db
        .prepare(
            "SELECT p.id,c.directory FROM projects p JOIN components c ON c.project_id=p.id
        WHERE p.workspace=?1 AND (?2='*' OR p.id=?2 OR (?2='favorites' AND p.favorite=1))
        AND NOT EXISTS(SELECT 1 FROM sleeping WHERE project=p.id) ORDER BY p.id,c.directory",
        )
        .map_err(|_| STORAGE)?;
    let mut rows = stmt.query([ws, &r.target]).map_err(|_| STORAGE)?;
    let mut seen = HashSet::new();
    while let Some(row) = rows.next().map_err(|_| STORAGE)? {
        let id: String = row.get(0).map_err(|_| STORAGE)?;
        let dir: String = row.get(1).map_err(|_| STORAGE)?;
        if dirty.is_some_and(|set| !set.contains(&dir)) {
            continue;
        }
        if r.action == "idle" && !seen.insert(id.clone()) {
            continue;
        }
        insert
            .execute([ws, &r.id, &r.name, &id, &dir, reason])
            .map_err(|_| STORAGE)?;
    }
    Ok(())
}

struct Job {
    id: i64,
    project: String,
    dir: String,
    rule: Rule,
    force: bool,
    revision: String,
}
fn eligible(db: &Connection, ws: &str, j: &Job) -> Result<()> {
    if read(db, ws)?.0 != j.revision {
        return Err(STALE);
    }
    if j.rule.action == "inventory" {
        return Ok(());
    }
    let present: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM components c JOIN projects p ON p.id=c.project_id WHERE
        p.workspace=? AND p.id=? AND c.directory=? AND (?!='favorites' OR p.favorite=1))",
            [ws, &j.project, &j.dir, &j.rule.target],
            |r| r.get(0),
        )
        .map_err(|_| STORAGE)?;
    if !present {
        return Err(PATH);
    }
    resources::require_awake(db, &j.project).map_err(|_| ASLEEP)
}

fn inspect(db: &Connection, root: &Path, j: &Job) -> Result<(String, String)> {
    let ws = key(root)?;
    let dir = local(root, &j.dir).filter(|d| d.is_dir()).ok_or(PATH)?;
    let evidence = firem_core::component(&dir)
        .map_err(|_| PATH)?
        .map(|c| c.evidence)
        .unwrap_or_default();
    let mut items = vec![];
    for kind in evidence.keys() {
        environments::probe(&dir, &j.dir, kind, &mut items)
    }
    let payload = json!(items);
    let diagnostics = payload
        .as_array()
        .ok_or(STORAGE)?
        .iter()
        .map(|e| e["runtime"]["diagnostics"].as_array().map_or(0, Vec::len))
        .sum::<usize>();
    let mut digest = Sha256::new();
    digest.update(json!(evidence).to_string());
    digest.update(payload.to_string());
    // Manifest content also covers ecosystems without a package adapter.
    for name in evidence.values().flatten().filter(|s| !is_script(s)) {
        let path = local(&dir, name).ok_or(PATH)?;
        let mut file = std::fs::File::open(path)
            .map_err(|_| PATH)?
            .take(8 * 1024 * 1024);
        let mut block = Sha256::new();
        std::io::copy(&mut file, &mut block).map_err(|_| PATH)?;
        digest.update(name);
        digest.update(block.finalize());
    }
    for marker in [
        "package-lock.json",
        "pnpm-lock.yaml",
        "npm-shrinkwrap.json",
        "yarn.lock",
        "uv.lock",
        "poetry.lock",
        ".python-version",
        ".node-version",
        ".nvmrc",
    ] {
        if let Some(path) = local(&dir, marker).filter(|p| p.is_file()) {
            let mut file = std::fs::File::open(path)
                .map_err(|_| PATH)?
                .take(8 * 1024 * 1024);
            let mut block = Sha256::new();
            std::io::copy(&mut file, &mut block).map_err(|_| PATH)?;
            digest.update(marker);
            digest.update(block.finalize());
        }
    }
    let hash = format!("{:x}", digest.finalize());
    let tx = transaction(db)?;
    eligible(&tx, ws, j)?;
    let old: Option<String> = tx
        .query_row(
            "SELECT digest FROM fingerprints WHERE project=? AND directory=?",
            [&j.project, &j.dir],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| STORAGE)?;
    let changed = old.as_ref() != Some(&hash);
    if changed || j.force {
        tx.execute(
            "DELETE FROM environments WHERE project_id=? AND directory=?",
            [&j.project, &j.dir],
        )
        .map_err(|_| STORAGE)?;
        environments::insert(&tx, &j.project, now(), &items).map_err(|_| STORAGE)?;
        tx.execute("UPDATE components SET evidence=?,checked_at=unixepoch() WHERE project_id=? AND directory=?",params![json!(evidence).to_string(),j.project,j.dir]).map_err(|_|STORAGE)?;
        tx.execute(
            "INSERT OR REPLACE INTO fingerprints VALUES(?,?,?)",
            [&j.project, &j.dir, &hash],
        )
        .map_err(|_| STORAGE)?;
    } else if j.rule.trigger != "change" {
        tx.execute(
            "UPDATE environments SET checked_at=unixepoch() WHERE project_id=? AND directory=?",
            [&j.project, &j.dir],
        )
        .map_err(|_| STORAGE)?;
    }
    tx.commit().map_err(|_| STORAGE)?;
    let mut note = if j.force {
        "已重建组件索引"
    } else if changed {
        "已更新组件索引"
    } else {
        "索引无变化"
    }
    .to_string();
    if j.rule.action == "diagnose" {
        note.push_str(&format!(" · {diagnostics} 条诊断"))
    }
    if evidence.is_empty() {
        note.push_str(" · 未找到清单或脚本，保留管理关系")
    }
    if changed && !snapshots::automatic_for(db, root, &j.project, Some(&j.dir)).is_empty() {
        return Ok((
            "warning".into(),
            format!("{note} · 自动快照未完成，请在项目中复查"),
        ));
    }
    Ok((
        if diagnostics > 0 && j.rule.action == "diagnose" {
            "warning"
        } else {
            "done"
        }
        .into(),
        note,
    ))
}

pub(super) fn is_script(name: &str) -> bool {
    matches!(
        name.rsplit('.').next(),
        Some("py" | "pyw" | "js" | "ts" | "mjs" | "cjs" | "jsx" | "tsx")
    )
}
fn execute(db: &Connection, root: &Path, j: &Job) -> Result<(String, String)> {
    eligible(db, key(root)?, j)?;
    match j.rule.action.as_str() {
        "index" | "diagnose" => inspect(db, root, j),
        "inventory" => {
            let (size, cache) = resources::usage(db, root)?;
            let warn = cache >= u64::from(j.rule.threshold) * 1048576;
            Ok((
                if warn { "warning" } else { "done" }.into(),
                format!(
                    "去重占用 {:.1} MiB · 可清缓存 {:.1} MiB{}",
                    size as f64 / 1048576.,
                    cache as f64 / 1048576.,
                    if warn {
                        " · 建议查看资源中心"
                    } else {
                        ""
                    }
                ),
            ))
        }
        "idle" => {
            let touched:u64=db.query_row("SELECT coalesce((SELECT observed FROM activity WHERE project=?1),max(checked_at)) FROM components WHERE project_id=?1",[&j.project],|row|row.get(0)).map_err(|_|STORAGE)?;
            let days = now().saturating_sub(touched) / 86400;
            let warn = days >= u64::from(j.rule.threshold);
            Ok((
                if warn { "warning" } else { "done" }.into(),
                format!(
                    "已观察到 {days} 天无活动{}",
                    if warn {
                        " · 可考虑休眠项目"
                    } else {
                        ""
                    }
                ),
            ))
        }
        _ => Err(BAD),
    }
}

pub(super) fn step(db: &Connection, root: &Path, mode: &str) -> Result<bool> {
    let ws = key(root)?;
    let tx = transaction(db)?;
    let (revision, settings) = read(&tx, ws)?;
    if settings.mode != mode {
        return Ok(false);
    }
    let row:Option<(i64,String,String,String,String)>=tx.query_row("SELECT id,rule,project,directory,trigger_kind FROM jobs WHERE workspace=? AND state='queued' ORDER BY id LIMIT 1",
        [ws],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional().map_err(|_|STORAGE)?;
    let Some((id, r, project, dir, reason)) = row else {
        return Ok(false);
    };
    let rule = settings
        .rules
        .into_iter()
        .find(|v| v.id == r && v.enabled)
        .ok_or(STALE)?;
    tx.execute(
        "UPDATE jobs SET state='running',started=unixepoch() WHERE id=?",
        [id],
    )
    .map_err(|_| STORAGE)?;
    tx.commit().map_err(|_| STORAGE)?;
    let job = Job {
        id,
        project,
        dir,
        force: reason == "manual" && rule.action == "index",
        rule,
        revision,
    };
    let (state, note) = execute(db, root, &job).unwrap_or_else(|err| {
        (
            if err == ASLEEP || err == STALE {
                "skipped"
            } else {
                "failed"
            }
            .into(),
            err.1.into(),
        )
    });
    db.execute(
        "UPDATE jobs SET state=?,note=?,finished=unixepoch() WHERE id=?",
        params![state, note, job.id],
    )
    .map_err(|_| STORAGE)?;
    Ok(true)
}
