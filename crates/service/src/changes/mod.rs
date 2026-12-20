mod files;
pub(crate) mod snapshots;
mod tools;
use crate::{environments, management::local, Fault, INVALID, STORAGE};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

type Result<T> = std::result::Result<T, Fault>;
const UNSAFE: Fault = (
    -32100,
    "仅支持独立的 Windows 虚拟环境和 npm 目录，不能含链接或共享安装",
);
const STALE: Fault = (-32101, "计划已过期或环境已改变，请刷新并重新预览");
const BUSY: Fault = (-32102, "该环境正在变更，请稍后刷新历史");
const IO: Fault = (-32103, "目录操作失败，请检查可用空间、文件占用和读写权限");
const VERIFY: Fault = (-32104, "安装版本或依赖关系未通过复查");
const TOOL: Fault = (
    -32105,
    "包管理器执行失败，请检查包版本、缓存、网络和工具安装",
);
const RECORD: Fault = (
    -32106,
    "安装记录不完整、涉及共享文件或目录外脚本，已停止变更",
);

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
struct Change {
    name: String,
    version: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Plan {
    plan_id: String,
    directory: String,
    scope: String,
    changes: Vec<Change>,
    offline: bool,
    baseline: String,
    target: String,
    tool: Option<PathBuf>,
    diff: Vec<Value>,
    warnings: Vec<String>,
    blockers: Vec<String>,
}

struct Target {
    dir: PathBuf,
    path: PathBuf,
    kind: &'static str,
    scope: String,
}

impl Target {
    fn resolve(db: &Connection, root: &Path, id: &str, dir: &str, scope: &str) -> Result<Self> {
        let evidence: String = db
            .query_row(
                "SELECT evidence FROM components WHERE project_id=?1 AND directory=?2",
                [id, dir],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| STORAGE)?
            .ok_or(STALE)?;
        let evidence: Value = serde_json::from_str(&evidence).map_err(|_| STORAGE)?;
        let dir = local(root, dir).filter(|p| p.is_dir()).ok_or(UNSAFE)?;
        let (kind, path) = match scope {
            ".venv" | "venv" => {
                let base = local(&dir, scope).ok_or(UNSAFE)?;
                let cfg = fs::read_to_string(local(&base, "pyvenv.cfg").ok_or(UNSAFE)?)
                    .map_err(|_| UNSAFE)?;
                if cfg.lines().any(|l| {
                    l.split_once('=').is_some_and(|(k, v)| {
                        k.trim() == "include-system-site-packages"
                            && v.trim().eq_ignore_ascii_case("true")
                    })
                }) {
                    return Err(UNSAFE);
                }
                let lib = local(&base, "Lib").filter(|p| p.is_dir()).ok_or(UNSAFE)?;
                ("Python", lib.join("site-packages"))
            }
            "node_modules" => {
                // A workspace parent can supply hoisted dependencies to this directory.
                for parent in dir.ancestors().skip(1).take_while(|p| p.starts_with(root)) {
                    if parent.join("pnpm-workspace.yaml").exists() {
                        return Err(UNSAFE);
                    }
                    if let Some(path) = local(parent, "package.json") {
                        let data = fs::read(path).map_err(|_| UNSAFE)?;
                        let manifest: Value = serde_json::from_slice(&data).map_err(|_| UNSAFE)?;
                        if manifest.get("workspaces").is_some() {
                            return Err(UNSAFE);
                        }
                    }
                }
                if [
                    "pnpm-lock.yaml",
                    "pnpm-workspace.yaml",
                    "yarn.lock",
                    "node_modules/.pnpm",
                ]
                .iter()
                .any(|s| dir.join(s).exists())
                {
                    return Err(UNSAFE);
                }
                let manifest: Value = serde_json::from_slice(
                    &fs::read(local(&dir, "package.json").ok_or(UNSAFE)?).map_err(|_| UNSAFE)?,
                )
                .map_err(|_| UNSAFE)?;
                if !manifest.is_object()
                    || manifest.get("workspaces").is_some()
                    || manifest["packageManager"]
                        .as_str()
                        .is_some_and(|s| !s.starts_with("npm@"))
                {
                    return Err(UNSAFE);
                }
                ("JS/TS", dir.join(scope))
            }
            _ => return Err(UNSAFE),
        };
        if evidence.get(kind).is_none() {
            return Err(UNSAFE);
        }
        files::check_directory(&path)?;
        Ok(Self {
            dir,
            path,
            kind,
            scope: scope.into(),
        })
    }
    fn inspect(&self) -> Result<Value> {
        let mut envs = vec![];
        environments::probe(&self.dir, ".", self.kind, &mut envs);
        let all = json!(envs);
        all.as_array()
            .unwrap()
            .iter()
            .find(|e| e["runtime"]["scope"] == self.scope)
            .cloned()
            .ok_or(UNSAFE)
    }
    fn sibling(&self, label: &str, token: &str) -> PathBuf {
        self.path.with_file_name(format!(".firem-{label}-{token}"))
    }
}

pub(crate) fn valid_pin(name: &str, version: &str, python: bool) -> bool {
    valid(
        &Change {
            name: name.to_owned(),
            version: Some(version.into()),
        },
        python,
    )
}
fn valid(change: &Change, py: bool) -> bool {
    let n = &change.name;
    let segment = |s: &str| {
        s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            && !s.ends_with('.')
    };
    let name_ok = if !py && n.starts_with('@') {
        n[1..]
            .split_once('/')
            .is_some_and(|(a, b)| segment(a) && segment(b))
    } else {
        segment(n)
    };
    if !name_ok
        || n.len() > 160
        || n != &n.to_ascii_lowercase()
        || matches!(
            n.as_str(),
            "pip" | "setuptools" | "wheel" | "node_modules" | "npm"
        )
    {
        return false;
    }
    change.version.as_ref().is_none_or(|v| {
        v.len() <= 64
            && v.starts_with(|c: char| c.is_ascii_digit())
            && v.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-+".contains(&c))
            && if py {
                v.parse::<pep440_rs::Version>().is_ok()
            } else {
                node_semver::Version::parse(v).is_ok_and(|x| x.to_string() == *v)
            }
    })
}

fn preview(db: &Connection, root: &Path, id: &str, args: &Value) -> Result<Value> {
    let dir = args["directory"].as_str().ok_or(INVALID)?;
    let scope = args["scope"].as_str().ok_or(INVALID)?;
    let target = Target::resolve(db, root, id, dir, scope)?;
    let _guard = files::lock(&target)?;
    snapshots::resources::require_awake(db, id)?;
    let py = target.kind == "Python";
    if !args["changes"]
        .as_array()
        .is_some_and(|items| items.iter().all(|item| item.get("version").is_some()))
    {
        return Err(INVALID);
    }
    let mut changes: Vec<Change> =
        serde_json::from_value(args["changes"].clone()).map_err(|_| INVALID)?;
    if changes.is_empty() || changes.len() > 20 {
        return Err(INVALID);
    }
    let mut names = BTreeSet::new();
    for c in &mut changes {
        c.name = c.name.to_ascii_lowercase();
        if !valid(c, py) {
            return Err((-32602, "包名或版本无效，请填写包名及精确版本"));
        }
        if py {
            c.name = c
                .name
                .split(['.', '_', '-'])
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("-")
        }
        if !valid(c, py) || !names.insert(c.name.clone()) {
            return Err((
                -32602,
                "请检查包名和精确版本，不能重复、指定路径、命令或管理工具自身",
            ));
        }
    }
    let offline = args
        .get("offline")
        .map(|v| v.as_bool().ok_or(INVALID))
        .transpose()?
        .unwrap_or(true);
    let tool = if changes.iter().any(|c| c.version.is_some()) {
        Some(tools::find(root, py)?)
    } else {
        None
    };
    let baseline = files::baseline(&target, tool.as_deref())?;
    let current = target.inspect()?;
    let mut diff = vec![];
    let mut blockers = vec![];
    let mut warnings =
        vec!["仅修改安装目录，不改清单和锁文件。重新安装可能覆盖本次结果。".to_string()];
    if current["runtime"]["complete"] != true && target.path.exists() {
        blockers.push("安装记录不完整，无法可靠核对影响范围。请先修复元数据。".into())
    }
    if current["runtime"]["compatible"] == false {
        warnings.push("运行时不满足项目要求，修改包不会修复运行时。".into())
    }
    if !offline && tool.is_some() {
        warnings.push("授权后将向公共包源请求所选包及适用的依赖，下载的代码可能在以后运行。".into())
    }
    warnings.push(
        if py {
            "仅安装纯 Python wheel，不自动安装传递依赖，不支持目录外脚本。"
        } else {
            "npm 禁用安装脚本和命令链接，新增依赖放在目标包内，已有命令链接不会更新。"
        }
        .into(),
    );
    for c in &changes {
        let p = &current["packages"][&c.name];
        let old = p["installed"].as_str();
        if old.is_none()
            && !py
            && target
                .path
                .join(c.name.replace('/', std::path::MAIN_SEPARATOR_STR))
                .exists()
        {
            blockers.push(format!("{} 的目录已存在但包身份未验证", c.name));
        }
        let new = c.version.as_deref();
        if old == new {
            blockers.push(format!("{} 没有可应用的版本变化", c.name))
        }
        if let Some(v) = new {
            if let Some(spec) = p["declared"].as_str() {
                if environments::satisfies(target.kind, spec, v) != Some(true) {
                    warnings.push(format!("{} {} 与声明 {} 不符或无法验证", c.name, v, spec))
                }
            }
            if let Some(lock) = p["locked"].as_str() {
                if lock != v {
                    warnings.push(format!("{} 将偏离锁定版本 {}", c.name, lock))
                }
            }
        } else if p["declared"].is_string() {
            warnings.push(format!("{} 卸载后仍有直接声明", c.name))
        }
        for edge in current["runtime"]["constraints"].as_array().unwrap() {
            if edge["name"] != c.name {
                continue;
            }
            let parent = edge["parent"].as_str().unwrap();
            if names.contains(parent) {
                continue;
            }
            let spec = edge["spec"].as_str().unwrap();
            if new.and_then(|v| environments::satisfies(target.kind, spec, v)) != Some(true) {
                blockers.push(format!(
                    "{parent} 要求 {} {spec}，目标版本无法满足或验证",
                    c.name
                ))
            }
        }
        let action = match (old, new) {
            (None, Some(_)) => "install",
            (_, None) => "remove",
            (Some(a), Some(b)) => {
                if environments::satisfies(target.kind, &format!(">{a}"), b) == Some(true) {
                    "upgrade"
                } else {
                    "downgrade"
                }
            }
        };
        diff.push(json!({"name":c.name,"from":old,"to":new,"action":action,"declared":p["declared"],"locked":p["locked"],"via":p["via"]}));
    }
    if baseline != files::baseline(&target, tool.as_deref())? {
        return Err(STALE);
    }
    let plan_id = Uuid::new_v4().to_string();
    warnings.push(format!("恢复点位于安装目录旁的 .firem-restore-{plan_id}，请勿提交到版本库。若原目录不存在，将记录其缺失状态。"));
    let plan = Plan {
        plan_id,
        directory: dir.into(),
        scope: scope.into(),
        changes,
        offline,
        baseline,
        target: target.path.display().to_string(),
        tool,
        diff,
        warnings,
        blockers,
    };
    let result = json!(plan);
    db.execute(
        "INSERT INTO change_plans(id,project_id,status,plan) VALUES(?1,?2,'pending',?3)",
        params![plan.plan_id, id, result.to_string()],
    )
    .map_err(|_| STORAGE)?;
    Ok(result)
}

fn status(db: &Connection, token: &str, state: &str, result: &Value) -> Result<()> {
    db.execute(
        "UPDATE change_plans SET status=?1,result=?2 WHERE id=?3",
        params![state, result.to_string(), token],
    )
    .map_err(|_| STORAGE)?;
    Ok(())
}

fn history(db: &Connection, root: &Path, id: &str) -> Result<Value> {
    let mut stmt=db.prepare("SELECT plan,status,result,created FROM change_plans WHERE project_id=?1 ORDER BY rowid DESC").map_err(|_|STORAGE)?;
    let mut rows = stmt.query([id]).map_err(|_| STORAGE)?;
    let mut items = vec![];
    while let Some(row) = rows.next().map_err(|_| STORAGE)? {
        let mut plan: Value = serde_json::from_str(&row.get::<_, String>(0).map_err(|_| STORAGE)?)
            .map_err(|_| STORAGE)?;
        let mut state: String = row.get(1).map_err(|_| STORAGE)?;
        let mut report: Value =
            serde_json::from_str(&row.get::<_, String>(2).map_err(|_| STORAGE)?)
                .map_err(|_| STORAGE)?;
        if matches!(state.as_str(), "preparing" | "switching" | "restoring") {
            if let Ok(t) = Target::resolve(
                db,
                root,
                id,
                plan["directory"].as_str().ok_or(STORAGE)?,
                plan["scope"].as_str().ok_or(STORAGE)?,
            ) {
                if let Ok(_guard) = files::lock(&t) {
                    state = "interrupted".into();
                    let observed = files::fingerprint(&t.path).ok();
                    let message = match observed.as_deref() {
                        Some(hash) if report["original"] == hash => "已核对，当前目录与变更前一致",
                        Some(hash) if report["after"] == hash => "已核对，当前目录与准备的副本一致",
                        Some(_) if !t.path.exists() => "当前安装目录缺失，请检查恢复目录",
                        Some(_) => "当前安装目录与记录不一致，请手动核对",
                        None => "当前安装目录不可读，请手动核对",
                    };
                    report["reconciliation"] = json!(message);
                    report["observed"] = json!(observed);
                }
            }
        }
        plan["status"] = json!(state);
        plan["result"] = report;
        plan["created"] = json!(row.get::<_, i64>(3).map_err(|_| STORAGE)?);
        items.push(plan)
    }
    Ok(json!({"items":items}))
}

fn verify(plan: &Plan, before: &Value, after: &Value) -> Result<()> {
    if after["runtime"]["complete"] != true {
        return Err(VERIFY);
    }
    let pkgs = &after["packages"];
    for change in &plan.changes {
        if pkgs[&change.name]["installed"].as_str() != change.version.as_deref() {
            return Err(VERIFY);
        }
    }
    let old = before["runtime"]["diagnostics"].as_array().ok_or(VERIFY)?;
    for d in after["runtime"]["diagnostics"].as_array().ok_or(VERIFY)? {
        if d["parent"].is_string() && d["code"] != "unknown" && !old.contains(d) {
            return Err(VERIFY);
        }
    }
    Ok(())
}

fn temporary(root: &Path, plan: &Plan) -> Result<Target> {
    let path = if plan.scope == "node_modules" {
        root.join("node_modules")
    } else {
        let base = root.join(&plan.scope);
        fs::create_dir_all(base.join("Lib")).map_err(|_| IO)?;
        fs::write(
            base.join("pyvenv.cfg"),
            "include-system-site-packages = false",
        )
        .map_err(|_| IO)?;
        base.join("Lib").join("site-packages")
    };
    Ok(Target {
        dir: root.to_owned(),
        path,
        scope: plan.scope.clone(),
        kind: if plan.scope == "node_modules" {
            "JS/TS"
        } else {
            "Python"
        },
    })
}

fn execute(
    db: &Connection,
    root: &Path,
    id: &str,
    plan: &Plan,
    target: &Target,
    data: &Path,
) -> Result<Value> {
    let token = &plan.plan_id;
    let work = data.join(format!("prepare-{token}"));
    let stage = target.sibling("stage", token);
    let backup = target.sibling("restore", token);
    let before = target.inspect()?;
    let original = files::fingerprint(&target.path)?;
    let existed = target.path.exists();
    let mut result =
        json!({"step":"准备安装目录","original":original,"existed":existed,"backup":backup});
    status(db, token, "preparing", &result)?;
    let mut made_stage = false;
    let mut made_work = false;
    let outcome = (|| -> Result<()> {
        fs::create_dir(&work).map_err(|_| IO)?;
        made_work = true;
        fs::create_dir(&stage).map_err(|_| IO)?;
        made_stage = true;
        let candidate = temporary(&stage, plan)?;
        if existed {
            if files::copy(&target.path, &candidate.path)? != original {
                return Err(STALE);
            }
        } else {
            fs::create_dir(&candidate.path).map_err(|_| IO)?
        }
        result["step"] = json!("准备包并检查临时副本");
        status(db, token, "preparing", &result)?;
        tools::prepare(plan, &candidate.path, &work, data)?;
        let prepared = files::fingerprint(&candidate.path)?;
        verify(plan, &before, &candidate.inspect()?)?;
        result["step"] = json!("提交前复核");
        let current = Target::resolve(db, root, id, &plan.directory, &plan.scope)?;
        if current.path != target.path
            || files::baseline(target, plan.tool.as_deref())? != plan.baseline
        {
            return Err(STALE);
        }
        if files::fingerprint(&candidate.path)? != prepared {
            return Err(STALE);
        }
        result["after"] = json!(prepared);
        result["step"] = json!("切换目录");
        status(db, token, "switching", &result)?;
        files::swap(&candidate.path, &target.path, &backup)?;
        result["step"] = json!("复查安装版本");
        let check = (|| -> Result<()> {
            if files::fingerprint(&target.path)? != prepared
                || files::fingerprint(&backup)? != original
            {
                return Err(VERIFY);
            }
            let after = target.inspect()?;
            verify(plan, &before, &after)?;
            result["remaining"] = after["runtime"]["diagnostics"].clone();
            Ok(())
        })();
        if check.is_err() {
            if files::fingerprint(&target.path)? == prepared
                && files::fingerprint(&backup)? == original
            {
                files::swap(&backup, &target.path, &target.sibling("failed", token))?;
                result["rolledBack"] = json!(true);
            }
            return Err(VERIFY);
        }
        result["step"] = json!("安装目录和版本已验证");
        Ok(())
    })();
    // These two UUID directories are created by this invocation, never project paths.
    if made_work && work.is_dir() {
        let _ = fs::remove_dir_all(&work);
    }
    if made_stage && stage.is_dir() {
        let _ = fs::remove_dir_all(&stage);
    }
    let state = match outcome {
        Ok(()) => "applied",
        Err((code, msg)) => {
            result["error"] = json!(msg);
            result["code"] = json!(code);
            result["unchanged"] =
                json!(files::fingerprint(&target.path).ok().as_ref() == Some(&original));
            if code == STALE.0 {
                "stale"
            } else {
                "failed"
            }
        }
    };
    status(db, token, state, &result)?;
    Ok(json!({"planId":token,"status":state,"result":result}))
}

pub fn handle(
    db: &mut Connection,
    root: &Path,
    id: &str,
    method: &str,
    args: &Value,
) -> Result<Value> {
    if method == "v1.preview" {
        return preview(db, root, id, args);
    }
    if method == "v1.history" {
        return history(db, root, id);
    }
    let token = args["planId"].as_str().ok_or(INVALID)?;
    let (raw, state, report): (String, String, String) = db
        .query_row(
            "SELECT plan,status,result FROM change_plans WHERE id=?1 AND project_id=?2",
            [token, id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|_| STORAGE)?
        .ok_or(STALE)?;
    let plan: Plan = serde_json::from_str(&raw).map_err(|_| STORAGE)?;
    if plan.plan_id != token || Uuid::parse_str(token).is_err() {
        return Err(STALE);
    }
    let restoring = method == "v1.restore";
    if (!restoring && state != "pending") || (restoring && state != "applied") {
        return Err(STALE);
    }
    let approve = args["approve"].as_bool().ok_or(INVALID)?;
    if !approve && !restoring {
        if db
            .execute(
                "UPDATE change_plans SET status='rejected' WHERE id=?1 AND status='pending'",
                [token],
            )
            .map_err(|_| STORAGE)?
            == 0
        {
            return Err(STALE);
        }
        return Ok(json!({"status":"rejected","planId":token}));
    }
    if !approve || !plan.blockers.is_empty() {
        return Err(INVALID);
    }
    let target = Target::resolve(db, root, id, &plan.directory, &plan.scope)?;
    let _guard = files::lock(&target)?;
    snapshots::resources::require_awake(db, id)?;
    if target.path.display().to_string() != plan.target {
        return Err(STALE);
    }
    let mut result = if restoring {
        let mut report: Value = serde_json::from_str(&report).map_err(|_| STORAGE)?;
        let backup = target.sibling("restore", token);
        if report["after"] != files::fingerprint(&target.path)?
            || report["original"] != files::fingerprint(&backup)?
        {
            return Err(STALE);
        }
        if db
            .execute(
                "UPDATE change_plans SET status='restoring' WHERE id=?1 AND status='applied'",
                [token],
            )
            .map_err(|_| STORAGE)?
            == 0
        {
            return Err(STALE);
        }
        let previous = target.sibling("replaced", token);
        if let Err(err) = files::swap(&backup, &target.path, &previous) {
            report["error"] = json!(err.1);
            report["step"] = json!("恢复切换失败");
            status(
                db,
                token,
                if err == IO { "applied" } else { "failed" },
                &report,
            )?;
            return Err(err);
        }
        if report["original"] != files::fingerprint(&target.path)? {
            report["error"] = json!(VERIFY.1);
            report["step"] = json!("恢复后验证失败");
            report["replaced"] = json!(previous);
            status(db, token, "failed", &report)?;
            return Err(VERIFY);
        }
        report["error"] = Value::Null;
        report["step"] = json!("已恢复并核对原始安装目录");
        report["replaced"] = json!(previous);
        status(db, token, "restored", &report)?;
        json!({"planId":token,"status":"restored","result":report})
    } else {
        if plan
            .tool
            .as_ref()
            .is_some_and(|p| tools::find(root, target.kind == "Python").as_ref() != Ok(p))
            || files::baseline(&target, plan.tool.as_deref())? != plan.baseline
        {
            db.execute(
                "UPDATE change_plans SET status='stale' WHERE id=?1 AND status='pending'",
                [token],
            )
            .map_err(|_| STORAGE)?;
            return Err(STALE);
        }
        if db
            .execute(
                "UPDATE change_plans SET status='preparing' WHERE id=?1 AND status='pending'",
                [token],
            )
            .map_err(|_| STORAGE)?
            == 0
        {
            return Err(STALE);
        }
        let data = PathBuf::from(db.path().ok_or(STORAGE)?);
        execute(db, root, id, &plan, &target, data.parent().ok_or(STORAGE)?)?
    };
    drop(_guard);
    match crate::management::handle(db, root, "v1.inspect", &json!({"id":id})) {
        Ok(report) if args["includeInspection"] == true => result["inspection"] = report,
        Ok(_) => {}
        Err(_) => {
            db.execute("DELETE FROM environments WHERE project_id=?1", [id])
                .map_err(|_| STORAGE)?;
        }
    }
    Ok(result)
}
