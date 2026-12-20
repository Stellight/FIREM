mod archive;
pub(crate) mod resources;
use super::*;
use archive::{capture, Image, BROKEN};
use rusqlite::{Transaction, TransactionBehavior};

const MISSING: Fault = (-32201, "未找到该组件和环境的快照或方案");
const PROTECTED: Fault = (
    -32202,
    "当前方案、被方案引用的快照或待审批计划的来源不可删除",
);
const NAME: Fault = (-32205, "名称需为 1 至 60 个字符，方案名不能重复");
const DISK: Fault = (
    -32206,
    "恢复未完成，已保留现场，请检查恢复前快照和原目录副本",
);

// The handle spans the durable applying state. An interrupted process releases it
// even if the environment is missing. Reconciliation never replays a file operation.
fn operation_lock(db: &Connection, id: &str) -> Result<fs::File> {
    let project = Uuid::parse_str(id).map_err(|_| INVALID)?;
    files::exclusive(
        Path::new(db.path().ok_or(STORAGE)?).with_file_name(format!("operation-{project}.lock")),
    )
}

fn reconcile(
    db: &Connection,
    root: &Path,
    id: &str,
    args: &Value,
    resource: bool,
) -> Result<Value> {
    let token = field(args, "planId")?;
    let ws = root.to_str().ok_or(INVALID)?;
    if args["confirm"] != true || Uuid::parse_str(token).is_err() {
        return Err(INVALID);
    }
    let sql = if resource {
        "UPDATE resource_plans SET status='interrupted' WHERE id=?1 AND status='applying' AND workspace=?2 AND json_extract(request,'$.id')=?3"
    } else {
        "UPDATE snapshot_plans SET status='interrupted' WHERE id=?1 AND status='applying' AND project=?3 AND EXISTS(SELECT 1 FROM projects WHERE workspace=?2 AND id=?3)"
    };
    let _guard = operation_lock(db, id)?;
    if db.execute(sql, [token, ws, id]).map_err(|_| STORAGE)? != 1 {
        return Err(STALE);
    }
    Ok(json!({"planId":token,"status":"interrupted"}))
}

struct Slot {
    project: String,
    directory: String,
    scope: String,
    folder: PathBuf,
    target: Target,
}

fn field<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args[key].as_str().ok_or(INVALID)
}
fn label(args: &Value) -> Result<&str> {
    let name = field(args, "name")?.trim();
    if name.is_empty() || name.chars().count() > 60 || name.contains(char::is_control) {
        return Err(NAME);
    }
    Ok(name)
}
fn uuid() -> String {
    Uuid::new_v4().to_string()
}
fn transaction(db: &Connection) -> Result<Transaction<'_>> {
    Transaction::new_unchecked(db, TransactionBehavior::Immediate).map_err(|_| STORAGE)
}
fn parse(raw: String) -> Result<Value> {
    serde_json::from_str(&raw).map_err(|_| BROKEN)
}

impl Slot {
    fn resolve(
        db: &Connection,
        root: &Path,
        id: &str,
        directory: &str,
        scope: &str,
    ) -> Result<Self> {
        let dir = local(root, directory)
            .filter(|p| p.is_dir())
            .ok_or(UNSAFE)?;
        if !matches!(scope, "node_modules" | ".venv" | "venv") {
            return Err(UNSAFE);
        }
        let folder = dir.join(scope);
        files::check_directory(&folder)?;
        let target = if scope != "node_modules"
            && (!folder.exists() || !folder.join("Lib").exists())
        {
            if folder.exists() {
                let cfg = local(&folder, "pyvenv.cfg").ok_or(UNSAFE)?;
                if !cfg.is_file() || files::metadata(&folder.join("Lib"))?.is_some() {
                    return Err(UNSAFE);
                }
            }
            let allowed:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM components WHERE project_id=? AND directory=? AND json_type(evidence,'$.Python') IS NOT NULL)",[id,directory],|r|r.get(0)).map_err(|_|STORAGE)?;
            if !allowed {
                return Err(MISSING);
            }
            Target {
                dir,
                path: folder.join("Lib").join("site-packages"),
                kind: "Python",
                scope: scope.into(),
            }
        } else {
            Target::resolve(db, root, id, directory, scope)?
        };
        Ok(Self {
            project: id.into(),
            directory: directory.into(),
            scope: scope.into(),
            folder,
            target,
        })
    }

    fn keys(&self) -> [&str; 3] {
        [&self.project, &self.directory, &self.scope]
    }
    fn active(&self, db: &Connection) -> Result<Option<String>> {
        db.query_row(
            "SELECT id FROM profiles WHERE project=? AND directory=? AND scope=? AND active=1",
            self.keys(),
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| STORAGE)
    }
    fn head(&self, db: &Connection, profile: &str) -> Result<String> {
        db.query_row(
            "SELECT head FROM profiles WHERE project=? AND directory=? AND scope=? AND id=?",
            [&self.project, &self.directory, &self.scope, profile],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| STORAGE)?
        .ok_or(MISSING)
    }
    fn load(&self, db: &Connection, key: &str) -> Result<Image> {
        let (payload,expected):(String,String)=db.query_row("SELECT manifest,digest FROM snapshots WHERE project=? AND directory=? AND scope=? AND id=?",
          [&self.project,&self.directory,&self.scope,key],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(|_|STORAGE)?.ok_or(MISSING)?;
        let image: Image = serde_json::from_str(&payload).map_err(|_| BROKEN)?;
        if image.digest()? != expected {
            return Err(BROKEN);
        }
        Ok(image)
    }
    fn set_head(&self, db: &Connection, key: &str) -> Result<()> {
        if let Some(active) = self.active(db)? {
            db.execute("UPDATE profiles SET head=? WHERE id=?", [key, &active])
                .map_err(|_| STORAGE)?;
        } else {
            db.execute(
                "INSERT INTO profiles VALUES(?,?,?,?,'默认',?,1)",
                params![uuid(), self.project, self.directory, self.scope, key],
            )
            .map_err(|_| STORAGE)?;
        }
        Ok(())
    }
    fn record(&self, db: &Connection, image: &Image, name: &str, kind: &str) -> Result<String> {
        let key = uuid();
        db.execute("INSERT INTO snapshots(id,project,directory,scope,label,kind,digest,manifest,summary) VALUES(?,?,?,?,?,?,?,?,?)",
            params![key,self.project,self.directory,self.scope,name,kind,image.digest()?,image.encode()?,image.summary().to_string()]).map_err(|_|STORAGE)?;
        let mut stmt = db
            .prepare("INSERT INTO snapshot_refs VALUES(?,?)")
            .map_err(|_| STORAGE)?;
        for hash in image.refs() {
            stmt.execute([key.as_str(), hash]).map_err(|_| STORAGE)?;
        }
        Ok(key)
    }
    fn save(&self, db: &Connection, name: &str, auto: bool) -> Result<Value> {
        if !self.folder.is_dir() {
            return Err((-32207, "环境目录缺失，可从已有快照恢复"));
        }
        let image = capture(self, None)?;
        if auto {
            if let Some(active) = self.active(db)? {
                if self.load(db, &self.head(db, &active)?)?.digest()? == image.digest()? {
                    return Ok(json!({"unchanged":true}));
                }
            }
        }
        let tx = transaction(db)?;
        let stored = capture(self, Some(&tx))?;
        if image.digest()? != stored.digest()? {
            return Err(STALE);
        }
        let key = self.record(&tx, &stored, name, if auto { "auto" } else { "manual" })?;
        self.set_head(&tx, &key)?;
        if auto {
            tx.execute("DELETE FROM snapshots WHERE project=?1 AND kind='auto' AND id NOT IN (SELECT head FROM profiles) AND id NOT IN (SELECT source FROM snapshot_plans WHERE status IN ('pending','applying')) AND id NOT IN (SELECT id FROM snapshots WHERE project=?1 AND kind='auto' ORDER BY rowid DESC LIMIT 50)",[&self.project]).map_err(|_|STORAGE)?;
            gc(&tx)?;
        }
        tx.commit().map_err(|_| STORAGE)?;
        Ok(json!({"snapshotId":key}))
    }
    fn profile(&self, db: &Connection, args: &Value) -> Result<Value> {
        let tx = transaction(db)?;
        let action = field(args, "operation")?;
        let key = match action {
            "create" | "copy" => {
                let name = label(args)?;
                let source = if action == "copy" {
                    self.head(&tx, field(args, "profileId")?)?
                } else {
                    field(args, "snapshotId")?.to_owned()
                };
                if !self.load(&tx, &source)?.present {
                    return Err(MISSING);
                }
                let key = uuid();
                tx.execute(
                    "INSERT INTO profiles VALUES(?,?,?,?,?,?,0)",
                    params![key, self.project, self.directory, self.scope, name, source],
                )
                .map_err(|_| NAME)?;
                key
            }
            "rename" | "delete" => {
                let key = field(args, "profileId")?;
                self.head(&tx, key)?;
                if action == "rename" {
                    tx.execute("UPDATE profiles SET name=? WHERE id=?", [label(args)?, key])
                        .map_err(|_| NAME)?;
                } else {
                    if args["confirm"] != true || self.active(&tx)?.as_deref() == Some(key) {
                        return Err(PROTECTED);
                    }
                    tx.execute("DELETE FROM profiles WHERE id=?", [key])
                        .map_err(|_| STORAGE)?;
                }
                key.to_owned()
            }
            _ => return Err(INVALID),
        };
        tx.commit().map_err(|_| STORAGE)?;
        Ok(json!({"profileId":key}))
    }

    fn binding(
        &self,
        db: &Connection,
        live: &Image,
        key: &str,
        profile: Option<&str>,
    ) -> Result<String> {
        use sha2::{Digest, Sha256};
        let active = self.active(db)?;
        let current = active.as_deref().map(|a| self.head(db, a)).transpose()?;
        if let Some(profile) = profile {
            if Some(profile) == active.as_deref() || self.head(db, profile)? != key {
                return Err(STALE);
            }
        }
        let data = json!([
            self.folder,
            active,
            current,
            live.digest()?,
            self.load(db, key)?.digest()?,
            profile
        ]);
        Ok(format!("{:x}", Sha256::digest(data.to_string().as_bytes())))
    }

    fn preview(&self, db: &Connection, args: &Value) -> Result<Value> {
        let profile = args["profileId"].as_str();
        let key = match profile {
            Some(p) => self.head(db, p)?,
            None => field(args, "snapshotId")?.to_owned(),
        };
        let source = self.load(db, &key)?;
        let live = capture(self, None)?;
        let baseline = self.binding(db, &live, &key, profile)?;
        let token = uuid();
        let tx = transaction(db)?;
        tx.execute("UPDATE snapshot_plans SET status='stale' WHERE project=? AND directory=? AND scope=? AND status='pending'",self.keys()).map_err(|_|STORAGE)?;
        tx.execute("INSERT INTO snapshot_plans(id,project,directory,scope,source,profile,baseline,status) VALUES(?,?,?,?,?,?,?,'pending')",
            params![token,self.project,self.directory,self.scope,key,profile,baseline]).map_err(|_|STORAGE)?;
        tx.commit().map_err(|_| STORAGE)?;
        Ok(
            json!({"planId":token,"target":self.folder,"snapshotId":key,"profileId":profile,"baseline":baseline,"diff":archive::diff(&live,&source)}),
        )
    }
}

fn gc(db: &Connection) -> Result<()> {
    db.execute("DELETE FROM vault.chunks WHERE NOT EXISTS(SELECT 1 FROM snapshot_refs WHERE hash=chunks.hash)",[]).map_err(|_|STORAGE)?;
    Ok(())
}

fn list(db: &Connection, id: &str) -> Result<Value> {
    fn rows(db: &Connection, id: &str, sql: &str) -> Result<Vec<Value>> {
        let mut stmt = db.prepare(sql).map_err(|_| STORAGE)?;
        let values = stmt
            .query_map([id], |r| r.get::<_, String>(0))
            .map_err(|_| STORAGE)?;
        values.map(|v| parse(v.map_err(|_| STORAGE)?)).collect()
    }
    let history=rows(db,id,"SELECT json_object('id',id,'directory',directory,'scope',scope,'name',label,'kind',kind,'created',created,'summary',json(summary)) FROM snapshots WHERE project=? ORDER BY rowid DESC")?;
    let profiles=rows(db,id,"SELECT json_object('id',id,'directory',directory,'scope',scope,'name',name,'head',head,'active',active) FROM profiles WHERE project=? ORDER BY rowid")?;
    let settings=rows(db,id,"SELECT json_object('directory',directory,'scope',scope) FROM snapshot_settings WHERE project=? AND enabled=1")?;
    let pending=rows(db,id,"SELECT json_object('planId',id,'directory',directory,'scope',scope,'created',created) FROM snapshot_plans WHERE project=? AND status='pending'")?;
    let events=rows(db,id,"SELECT json_object('planId',id,'directory',directory,'scope',scope,'status',status,'created',created,'snapshotId',source,'checkpoint',checkpoint) FROM snapshot_plans WHERE project=? AND status NOT IN ('pending','rejected') ORDER BY rowid DESC LIMIT 100")?;
    Ok(
        json!({"snapshots":history,"profiles":profiles,"automatic":settings,"events":events,"pending":pending}),
    )
}

impl Slot {
    fn pending(&self, db: &Connection, token: &str) -> Result<(String, Option<String>, String)> {
        db.query_row(
            "SELECT source,profile,baseline FROM snapshot_plans WHERE project=? AND directory=? AND scope=? AND id=? AND status='pending'",
            [&self.project,&self.directory,&self.scope,token],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(|_|STORAGE)?.ok_or(STALE)
    }

    fn review(&self, db: &Connection, args: &Value) -> Result<Value> {
        let token = field(args, "planId")?;
        let (key, profile, baseline) = self.pending(db, token)?;
        let source = self.load(db, &key)?;
        let live = capture(self, None)?;
        if self.binding(db, &live, &key, profile.as_deref())? != baseline {
            return Err(STALE);
        }
        Ok(
            json!({"planId":token,"target":self.folder,"snapshotId":key,"profileId":profile,
            "baseline":baseline,"diff":archive::diff(&live,&source)}),
        )
    }

    fn decide(&self, db: &Connection, args: &Value) -> Result<Value> {
        let token = field(args, "planId")?;
        if Uuid::parse_str(token).is_err() {
            return Err(INVALID);
        }
        let (key, profile, baseline) = self.pending(db, token)?;
        let set_status = |state: &str| {
            db.execute(
                "UPDATE snapshot_plans SET status=? WHERE id=?",
                [state, token],
            )
            .map_err(|_| STORAGE)
        };
        if !args["approve"].as_bool().ok_or(INVALID)? {
            set_status("rejected")?;
            return Ok(json!({"status":"rejected"}));
        }
        let source = self.load(db, &key)?;
        let stage = self.folder.with_file_name(format!(".firem-stage-{token}"));
        let backup = self.folder.with_file_name(format!(".firem-before-{token}"));
        let failed = self.folder.with_file_name(format!(".firem-failed-{token}"));
        if files::metadata(&stage)?.is_some() || files::metadata(&backup)?.is_some() {
            return Err(STALE);
        }
        let live = capture(self, None)?;
        if self.binding(db, &live, &key, profile.as_deref())? != baseline {
            set_status("stale")?;
            return Err(STALE);
        }
        // Create a unique container before extracting. No archive path comes from the client.
        fs::create_dir(&stage).map_err(|_| IO)?;
        let payload = stage.join("environment");
        let py = self.scope != "node_modules";
        let outcome = (|| -> Result<Value> {
            source.materialize(db, &payload)?;
            if py && source.present && live.present && self.folder.join("Lib").is_dir() {
                // Previous v0.3 restore points belong to this installation, not the archived profile.
                let lib = self.folder.join("Lib");
                for entry in fs::read_dir(lib).map_err(|_| IO)? {
                    let entry = entry.map_err(|_| IO)?;
                    if archive::marker(&format!("Lib/{}", entry.file_name().to_string_lossy())) {
                        files::copy(&entry.path(), &payload.join("Lib").join(entry.file_name()))?;
                    }
                }
            }
            source.verify(&payload, py)?;
            let tx = transaction(db)?;
            let saved = capture(self, Some(&tx))?;
            if self.binding(&tx, &saved, &key, profile.as_deref())? != baseline {
                return Err(STALE);
            }
            let checkpoint = self.record(&tx, &saved, "恢复前自动保护", "protected")?;
            if tx.execute("UPDATE snapshot_plans SET status='applying',checkpoint=? WHERE id=? AND status='pending'",[&checkpoint,token]).map_err(|_|STORAGE)?!=1{return Err(STALE)}
            tx.commit().map_err(|_| STORAGE)?;
            if self.binding(db, &capture(self, None)?, &key, profile.as_deref())? != baseline {
                return Err(STALE);
            }
            files::swap(&payload, &self.folder, &backup)?;
            let commit = (|| -> Result<()> {
                saved.verify(&backup, py)?;
                source.verify(&self.folder, py)?;
                let tx = transaction(db)?;
                if let Some(next) = &profile {
                    if saved.present {
                        self.set_head(&tx, &checkpoint)?;
                    }
                    tx.execute(
                        "UPDATE profiles SET active=0 WHERE project=? AND directory=? AND scope=?",
                        self.keys(),
                    )
                    .map_err(|_| STORAGE)?;
                    if tx
                        .execute(
                            "UPDATE profiles SET active=1 WHERE id=? AND head=?",
                            [next, &key],
                        )
                        .map_err(|_| STORAGE)?
                        != 1
                    {
                        return Err(STALE);
                    }
                } else {
                    self.set_head(&tx, &key)?;
                }
                tx.execute(
                    "UPDATE snapshot_plans SET status='restored' WHERE id=?",
                    [token],
                )
                .map_err(|_| STORAGE)?;
                tx.execute(
                    "DELETE FROM environments WHERE project_id=? AND directory=?",
                    [&self.project, &self.directory],
                )
                .map_err(|_| STORAGE)?;
                tx.commit().map_err(|_| STORAGE)
            })();
            if let Err(error) = commit {
                if saved.verify(&backup, py).is_err()
                    || files::swap(&backup, &self.folder, &failed).is_err()
                {
                    return Err(DISK);
                }
                return Err(error);
            }
            Ok(
                json!({"status":"restored","checkpoint":checkpoint,"previous":if saved.present{Some(backup.clone())}else{None},"verified":true}),
            )
        })();
        if outcome != Err(DISK) {
            let _ = fs::remove_dir_all(&stage);
        }
        if let Err(error) = outcome {
            set_status(if error == STALE { "stale" } else { "failed" })?;
            return Err(error);
        }
        outcome
    }
}

pub(crate) fn handle(db: &mut Connection, root: &Path, id: &str, args: &Value) -> Result<Value> {
    let action = field(args, "action")?;
    if action == "reconcile" {
        return reconcile(db, root, id, args, false);
    }
    if action == "list" {
        return list(db, id);
    }
    let slot = Slot::resolve(
        db,
        root,
        id,
        field(args, "directory")?,
        field(args, "scope")?,
    )?;
    let guard = files::lock(&slot.target)?;
    if action != "compare" {
        resources::require_awake(db, id)?;
    }
    archive::attach(db)?;
    match action {
        "save" => slot.save(db, label(args)?, false),
        "profile" => slot.profile(db, args),
        "compare" => {
            let from = slot.load(db, field(args, "from")?)?;
            let to = if args["to"].is_null() {
                capture(&slot, None)?
            } else {
                slot.load(db, field(args, "to")?)?
            };
            Ok(archive::diff(&from, &to))
        }
        "preview" => slot.preview(db, args),
        "review" => slot.review(db, args),
        "decide" => {
            let _operation = operation_lock(db, id)?;
            let mut value = slot.decide(db, args)?;
            value["planId"] = args["planId"].clone();
            drop(guard);
            if value["status"] == "restored" {
                post_inspection(db, root, id, args, &mut value);
            }
            Ok(value)
        }
        "delete" => {
            if args["confirm"] != true {
                return Err(INVALID);
            }
            let key = field(args, "snapshotId")?;
            let tx = transaction(db)?;
            slot.load(&tx, key)?;
            if tx.execute("DELETE FROM snapshots WHERE id=?1 AND id NOT IN (SELECT head FROM profiles) AND id NOT IN (SELECT source FROM snapshot_plans WHERE status IN ('pending','applying'))",[key]).map_err(|_|PROTECTED)?==0{return Err(PROTECTED)}
            gc(&tx)?;
            tx.commit().map_err(|_| STORAGE)?;
            Ok(json!({"deleted":true}))
        }
        "automatic" => {
            let enabled = args["enabled"].as_bool().ok_or(INVALID)?;
            if enabled && slot.active(db)?.is_none() {
                return Err((-32208, "请先保存第一份快照"));
            }
            db.execute(
                "INSERT OR REPLACE INTO snapshot_settings VALUES(?,?,?,?)",
                params![id, slot.directory, slot.scope, enabled],
            )
            .map_err(|_| STORAGE)?;
            Ok(json!({"enabled":enabled}))
        }
        _ => Err(INVALID),
    }
}

pub(crate) fn automatic(db: &Connection, root: &Path, id: &str) -> Vec<String> {
    automatic_for(db, root, id, None)
}
pub(crate) fn automatic_for(
    db: &Connection,
    root: &Path,
    id: &str,
    only: Option<&str>,
) -> Vec<String> {
    let work = (|| -> Result<Vec<String>> {
        let mut stmt = db
            .prepare("SELECT directory,scope FROM snapshot_settings WHERE project=? AND enabled=1")
            .map_err(|_| STORAGE)?;
        let slots = stmt
            .query_map([id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|_| STORAGE)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| STORAGE)?;
        drop(stmt);
        let mut warnings = vec![];
        for (dir, scope) in slots {
            if only.is_some_and(|d| d != dir) {
                continue;
            }
            let result = (|| -> Result<()> {
                let slot = Slot::resolve(db, root, id, &dir, &scope)?;
                let _guard = files::lock(&slot.target)?;
                archive::attach(db)?;
                slot.save(db, "环境变化", true)?;
                Ok(())
            })();
            if let Err((_, msg)) = result {
                warnings.push(format!("{dir} / {scope} · {msg}"))
            }
        }
        Ok(warnings)
    })();
    work.unwrap_or_else(|e| vec![e.1.into()])
}

fn post_inspection(db: &mut Connection, root: &Path, id: &str, args: &Value, result: &mut Value) {
    match crate::management::handle(db, root, "v1.inspect", &json!({"id":id})) {
        Ok(mut report) if args["includeInspection"] == true => {
            if args["summaryOnly"] == true {
                crate::queries::compact(&mut report);
            }
            result["inspection"] = report;
        }
        Ok(_) => {}
        Err((_, message)) => result["inspectionWarning"] = json!(message),
    }
}
