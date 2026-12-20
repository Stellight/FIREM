use super::*;
#[path = "inventory.rs"]
mod inventory;

const BLOCKED: Fault = (
    -32300,
    "资源包含共享引用、恢复点或未知文件，或环境不受支持，已停止操作",
);
const ASLEEP: Fault = (-32301, "项目正在休眠，请先在资源中心唤醒");
const OCCUPIED: Fault = (
    -32302,
    "原路径已有不同内容，已保留现场。请先移开该目录再唤醒",
);
const INTERRUPTED: Fault = (
    -32303,
    "休眠未完全释放空间。快照已保护，请检查 .firem-sleep- 目录并使用唤醒恢复",
);

pub(crate) fn require_awake(db: &Connection, id: &str) -> Result<()> {
    let sleeping: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sleeping WHERE project=?)",
            [id],
            |r| r.get(0),
        )
        .map_err(|_| STORAGE)?;
    if sleeping {
        Err(ASLEEP)
    } else {
        Ok(())
    }
}

struct Work {
    root: PathBuf,
    slot: Option<Slot>,
    path: PathBuf,
    scope: String,
    fingerprint: String,
    snapshot: Option<String>,
    _guard: fs::File,
}

fn prepare(db: &Connection, root: &Path, args: &Value) -> Result<(Vec<Work>, Value)> {
    let op = field(args, "operation")?;
    let id = field(args, "id")?;
    let project = inventory::scan(db, root)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or(STALE)?;
    let clean = op == "clean";
    if !matches!(op, "sleep" | "wake" | "clean") || project.sleeping != (op == "wake") {
        return Err(BLOCKED);
    }
    if !clean
        && project
            .items
            .iter()
            .any(|i| i.kind == "other" && i.scope.is_empty() && local(root, &i.directory).is_none())
    {
        return Err(BLOCKED);
    }
    let mut selection = BTreeSet::new();
    if clean {
        for item in args["items"].as_array().ok_or(INVALID)? {
            if !selection.insert((field(item, "directory")?, field(item, "scope")?)) {
                return Err(INVALID);
            }
        }
    }
    let mut work = vec![];
    let mut rows = vec![];
    for item in &project.items {
        if clean {
            if item.kind != "cache"
                || !selection.remove(&(item.directory.as_str(), item.scope.as_str()))
            {
                continue;
            }
        } else if item.kind != "env" || (op == "wake" && item.snapshot.is_none()) {
            continue;
        }
        if !item.allowed {
            return Err(BLOCKED);
        }
        let scope = &item.scope;

        let slot = if clean {
            None
        } else {
            Some(Slot::resolve(db, root, id, &item.directory, scope)?)
        };
        let (path, guard) = if let Some(slot) = &slot {
            (slot.folder.clone(), files::lock(&slot.target)?)
        } else {
            let dir = local(root, &item.directory).ok_or(STALE)?;
            let path = local(&dir, scope).ok_or(STALE)?;
            let lock = if scope.starts_with("node_modules/") {
                dir.join("node_modules")
            } else {
                path.clone()
            };
            (path, files::lock_path(&lock)?)
        };
        let fingerprint = files::fingerprint(&path)?;
        let mut bytes = item.size.bytes;
        let mut changed = false;
        let digest = match &item.snapshot {
            Some(key) => {
                let slot = slot.as_ref().ok_or(INVALID)?;
                let image = slot.load(db, key)?;
                if path.exists() {
                    image.verify(&path, false).map_err(|_| OCCUPIED)?
                }
                changed = capture(slot, None)?.config != image.config;
                bytes = image.files.values().map(|f| f.size).sum();
                image.digest()?
            }
            None if !clean => {
                let image = capture(slot.as_ref().ok_or(INVALID)?, None)?;
                if !image.present {
                    return Err(STALE);
                }
                image.digest()?
            }
            None => String::new(),
        };
        rows.push(json!({"directory":item.directory,"scope":scope,"bytes":bytes,"configChanged":changed,"fingerprint":fingerprint,"digest":digest,"snapshot":item.snapshot}));
        work.push(Work {
            root: root.to_path_buf(),
            slot,
            path,
            scope: item.scope.clone(),
            fingerprint,
            snapshot: item.snapshot.clone(),
            _guard: guard,
        });
    }
    if work.is_empty() || !selection.is_empty() {
        return Err(INVALID);
    }
    Ok((
        work,
        json!({"project":project.path,"operation":op,"items":rows}),
    ))
}

impl Work {
    fn validate(&self, path: &Path) -> Result<()> {
        let relative = path
            .strip_prefix(&self.root)
            .map_err(|_| UNSAFE)?
            .to_str()
            .ok_or(UNSAFE)?;
        if local(&self.root, relative).as_deref() != Some(path) {
            return Err(STALE);
        }
        inventory::check(path, &self.scope)?;
        if files::fingerprint(path)? != self.fingerprint {
            return Err(STALE);
        }
        Ok(())
    }
    fn release(&self, op: &str) -> Result<()> {
        self.validate(&self.path)?;
        let staged = self.path.with_file_name(format!(".firem-{op}-{}", uuid()));
        fs::rename(&self.path, &staged).map_err(|_| IO)?;
        if let Err(e) = self.validate(&staged) {
            fs::rename(staged, &self.path).map_err(|_| DISK)?;
            return Err(e);
        }
        fs::remove_dir_all(&staged).map_err(|_| {
            (
                -32304,
                "清理未完成，请检查文件占用和 .firem-clean- 目录后重新盘点",
            )
        })
    }
}

fn apply(db: &Connection, root: &Path, args: &Value, baseline: &str) -> Result<Value> {
    let id = field(args, "id")?;
    let op = field(args, "operation")?;
    let (work, plan) = prepare(db, root, args)?;
    if plan.to_string() != baseline {
        return Err(STALE);
    }
    if op == "clean" {
        for w in &work {
            w.validate(&w.path)?
        }
        for w in &work {
            w.release(op)?
        }
        return Ok(json!({"status":"clean"}));
    }
    archive::attach(db)?;
    let tx = transaction(db)?;
    if op == "sleep" {
        require_awake(&tx, id)?;
        for (i, w) in work.iter().enumerate() {
            let slot = w.slot.as_ref().ok_or(INVALID)?;
            let image = capture(slot, Some(&tx))?;
            if image.digest()? != plan["items"][i]["digest"] {
                return Err(STALE);
            }
            let key = slot.record(&tx, &image, "休眠前环境", "sleep")?;
            // Read the compressed blocks back before releasing the original.
            let test = w.path.with_file_name(format!(".firem-check-{}", uuid()));
            let saved = slot.load(&tx, &key)?;
            let result = saved
                .materialize(&tx, &test)
                .and_then(|_| saved.verify(&test, false));
            let _ = fs::remove_dir_all(test);
            result?;
            tx.execute(
                "INSERT INTO sleeping VALUES(?,?,?,?)",
                params![id, slot.directory, w.scope, key],
            )
            .map_err(|_| STORAGE)?;
        }
        for w in &work {
            w.validate(&w.path)?
        }
    } else {
        for w in &work {
            let image = w
                .slot
                .as_ref()
                .ok_or(INVALID)?
                .load(&tx, w.snapshot.as_deref().ok_or(STALE)?)?;
            let slot = w.slot.as_ref().ok_or(INVALID)?;
            if local(root, &slot.directory).as_ref() != Some(&slot.target.dir) {
                return Err(STALE);
            }
            if files::metadata(&w.path)?.is_none() {
                let temp = w.path.with_file_name(format!(".firem-wake-{}", uuid()));
                let result = (|| {
                    image.materialize(&tx, &temp)?;
                    image.verify(&temp, false)?;
                    if files::metadata(&w.path)?.is_some() {
                        return Err(OCCUPIED);
                    }
                    fs::rename(&temp, &w.path).map_err(|_| IO)
                })();
                if result.is_err() {
                    let _ = fs::remove_dir_all(temp);
                }
                result?;
            }
            image.verify(&w.path, false).map_err(|_| OCCUPIED)?;
        }
        if tx
            .execute("DELETE FROM sleeping WHERE project=?", [id])
            .map_err(|_| STORAGE)?
            != work.len()
        {
            return Err(STALE);
        }
    }
    tx.execute("DELETE FROM environments WHERE project_id=?", [id])
        .map_err(|_| STORAGE)?;
    tx.commit().map_err(|_| STORAGE)?;
    // Committed sleep references make even a partially interrupted release recoverable.
    if op == "sleep" {
        for w in work {
            w.release(op).map_err(|_| INTERRUPTED)?
        }
    }
    Ok(json!({"status":op,"verified":true}))
}

pub(crate) fn handle(db: &mut Connection, root: &Path, args: &Value) -> Result<Value> {
    let workspace = root.to_str().ok_or(INVALID)?;
    match field(args, "action")? {
        "reconcile" => reconcile(db, root, field(args, "id")?, args, true),
        "list" => {
            let id = args
                .get("id")
                .map(|v| v.as_str().ok_or(INVALID))
                .transpose()?;
            if let Some(id) = id {
                let exists: bool = db
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM projects WHERE workspace=? AND id=?)",
                        [workspace, id],
                        |r| r.get(0),
                    )
                    .map_err(|_| STORAGE)?;
                if !exists {
                    return Err(crate::management::MISSING);
                }
            }
            // Shared links and redirected folders must be checked across the entire workspace.
            let mut projects = inventory::scan(db, root)?;
            projects.retain(|p| id.is_none_or(|i| i == p.id));
            let (bytes, cleanable) = totals(&projects);
            Ok(json!({"projects":projects,"uniqueBytes":bytes,"cleanableBytes":cleanable}))
        }
        "preview" => {
            let (_, mut plan) = prepare(db, root, args)?;
            let token = uuid();
            db.execute("INSERT INTO resource_plans(id,workspace,request,baseline,status) VALUES(?,?,?,?,'pending')",params![token,workspace,args.to_string(),plan.to_string()]).map_err(|_|STORAGE)?;
            plan["planId"] = json!(token);
            Ok(plan)
        }
        "review" | "decide" => {
            let token = field(args, "planId")?;
            let (raw,baseline):(String,String)=db.query_row("SELECT request,baseline FROM resource_plans WHERE id=? AND workspace=? AND status='pending' AND created>=unixepoch()-900",[token,workspace],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(|_|STORAGE)?.ok_or(STALE)?;
            let request = parse(raw)?;
            let id = field(&request, "id")?;
            if args.get("id").is_some_and(|v| v != id) {
                return Err(STALE);
            }
            if args["action"] == "review" {
                let (_work, mut plan) = prepare(db, root, &request)?;
                if plan.to_string() != baseline {
                    return Err(STALE);
                }
                let expires:i64=db.query_row("SELECT created+900 FROM resource_plans WHERE id=? AND workspace=? AND status='pending' AND created+900>=unixepoch()",[token,workspace],|r|r.get(0)).optional().map_err(|_|STORAGE)?.ok_or(STALE)?;
                plan["planId"] = json!(token);
                plan["expiresAt"] = json!(expires);
                return Ok(plan);
            }
            let approve = args["approve"].as_bool().ok_or(INVALID)?;
            let _operation = operation_lock(db, id)?;
            if db
                .execute(
                    "UPDATE resource_plans SET status=? WHERE id=? AND status='pending' AND created+900>=unixepoch()",
                    [if approve { "applying" } else { "rejected" }, token],
                )
                .map_err(|_| STORAGE)?
                != 1
            {
                return Err(STALE);
            }
            if !approve {
                return Ok(json!({"status":"rejected","planId":token}));
            }
            let result = apply(db, root, &request, &baseline);
            db.execute(
                "UPDATE resource_plans SET status=? WHERE id=?",
                [
                    match &result {
                        Ok(_) => "complete",
                        Err(e) if *e == STALE => "stale",
                        Err(_) => "failed",
                    },
                    token,
                ],
            )
            .map_err(|_| STORAGE)?;
            let mut value = result?;
            value["planId"] = json!(token);
            if request["operation"] == "wake" {
                post_inspection(db, root, id, args, &mut value);
            }
            Ok(value)
        }
        _ => Err(INVALID),
    }
}

pub(crate) fn usage(db: &Connection, root: &Path) -> Result<(u64, u64)> {
    Ok(totals(&inventory::scan(db, root)?))
}

fn totals(projects: &[inventory::Project]) -> (u64, u64) {
    let mut total = 0;
    let mut cache = 0;
    for item in projects.iter().flat_map(|p| &p.items) {
        total += item.size.unique;
        if item.kind == "cache" && item.allowed {
            cache += item.size.bytes
        }
    }
    (total, cache)
}
