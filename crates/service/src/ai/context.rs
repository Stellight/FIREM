use super::*;
use crate::management::{identity, local};
use regex::Regex;
use std::{fs::File, sync::LazyLock};

const SOURCE: Fault = (
    -32403,
    "仅接受当前组件内的普通 UTF-8 源文件，请检查路径、行号、链接和片段长度",
);
const PRIVATE: Fault = (
    -32404,
    "检测到可能的凭据、私钥或敏感内容，已阻止外发，请缩小范围",
);
static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(private[ _-]?key|api[ _-]?key|access[ _-]?key|secret|password|passwd|credential|authorization|bearer\s|token|密钥|口令|密码|令牌|sk-[a-z0-9_-]{8}|gh[pousr]_|github_pat_|AKIA[A-Z0-9]{16}|[a-z0-9_+/=-]{40,}|://[^/\s]+@)").unwrap()
});
static PACKAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(@[a-z0-9._-]+/)?[a-z0-9][a-z0-9._-]{0,120}$").unwrap());

pub fn sensitive(text: &str) -> bool {
    SECRET.is_match(text)
}
pub(crate) fn version(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| {
        s.len() <= 90
            && !sensitive(s)
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".*-+,^~<>=! |".contains(&b))
    })
}

fn snippet(db: &Connection, root: &Path, base: &Path, source: &Value, level: u8) -> Result<String> {
    if level < 2 {
        return Err(DENIED);
    }
    let relative = field(source, "path")?;
    let start = source["start"].as_u64().ok_or(SOURCE)?;
    let end = source["end"].as_u64().ok_or(SOURCE)?;
    if start == 0
        || end < start
        || end > 1_000_000
        || end - start >= if level == 3 { 120 } else { 40 }
        || relative.len() > 240
        || relative.contains(['\\', ':', '~'])
        || relative.split('/').any(|s| {
            s.is_empty()
                || s.starts_with('.')
                || s.ends_with([' ', '.'])
                || matches!(
                    s.to_ascii_lowercase().as_str(),
                    "node_modules"
                        | "venv"
                        | "__pycache__"
                        | "vendor"
                        | "dist"
                        | "build"
                        | "target"
                )
        })
    {
        return Err(SOURCE);
    }
    let path = local(base, relative)
        .ok_or(SOURCE)?
        .canonicalize()
        .map_err(|_| SOURCE)?;
    if !path.starts_with(base) {
        return Err(SOURCE);
    }
    if !matches!(
        path.extension().and_then(|s| s.to_str()),
        Some(
            "py" | "js"
                | "jsx"
                | "ts"
                | "tsx"
                | "mjs"
                | "cjs"
                | "cpp"
                | "c"
                | "h"
                | "hpp"
                | "cs"
                | "rs"
        )
    ) || sensitive(relative)
    {
        return Err(SOURCE);
    }
    // A nested component may belong to a different project with a stricter policy.
    let mut stmt=db.prepare("SELECT c.directory FROM components c JOIN projects p ON c.project_id=p.id WHERE p.workspace=?1 UNION SELECT directory FROM projects WHERE workspace=?1").map_err(|_|STORAGE)?;
    for row in stmt
        .query_map([root.to_str().ok_or(SOURCE)?], |r| r.get::<_, String>(0))
        .map_err(|_| STORAGE)?
    {
        if let Some(other) =
            local(root, &row.map_err(|_| STORAGE)?).and_then(|p| p.canonicalize().ok())
        {
            if other != base && other.starts_with(base) && path.starts_with(other) {
                return Err(SOURCE);
            }
        }
    }
    let file = File::open(&path).map_err(|_| SOURCE)?;
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 512 * 1024)
        || !matches!(identity(&file), Some((_, _, 1)))
    {
        return Err(SOURCE);
    }
    let mut text = String::new();
    file.take(512 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|_| SOURCE)?;
    if text.len() > 512 * 1024 || text.contains('\0') || text.contains("PRIVATE KEY-----") {
        return Err(PRIVATE);
    }
    let lines: Vec<_> = text
        .lines()
        .skip(start as usize - 1)
        .take((end - start + 1) as usize)
        .collect();
    let snippet = lines.join("\n");
    if lines.len() != (end - start + 1) as usize
        || snippet.trim().is_empty()
        || snippet.len() > 8192
    {
        return Err(SOURCE);
    }
    if sensitive(&snippet)
        || snippet
            .chars()
            .any(|c| matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return Err(PRIVATE);
    }
    Ok(snippet)
}

pub fn build(
    db: &Connection,
    root: &Path,
    id: &str,
    selection: &Value,
    level: u8,
) -> Result<Value> {
    let dir = field(selection, "directory")?;
    let scope = field(selection, "scope")?;
    let raw: String = db
        .query_row(
            "SELECT evidence FROM components WHERE project_id=? AND directory=?",
            [id, dir],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| STORAGE)?
        .ok_or(STALE)?;
    let evidence: Value = serde_json::from_str(&raw).map_err(|_| STORAGE)?;
    let base = local(root, dir).ok_or(STALE)?;
    let mut envs = vec![];
    for kind in ["Python", "JS/TS"] {
        if evidence.get(kind).is_some() {
            crate::environments::probe(&base, dir, kind, &mut envs)
        }
    }
    let env = envs
        .into_iter()
        .map(|e| json!(e))
        .find(|e| e["runtime"]["scope"] == scope)
        .ok_or(STALE)?;
    let mut context = summary(&env);
    if !selection["source"].is_null() {
        context["snippet"] = json!(snippet(db, root, &base, &selection["source"], level)?)
    }
    Ok(context)
}

fn pin(ctx: &Value, name: &str, version: &str) -> bool {
    let py = ctx["kind"] == "Python";
    if !crate::changes::valid_pin(name, version, py) {
        return false;
    }
    let mut found = false;
    for d in ctx["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["name"] == name)
    {
        if d["code"] == "runtime" || d["code"] == "unknown" || d["code"] == "lockConflict" {
            return false;
        }
        found = true;
        if d["installed"] == version || d["locked"].as_str().is_some_and(|s| s != version) {
            return false;
        }
        for spec in [&d["declared"], &d["constraint"]]
            .into_iter()
            .filter_map(Value::as_str)
        {
            if d["code"] == "lockMismatch" && d["locked"] == spec {
                continue;
            }
            if crate::environments::satisfies(ctx["kind"].as_str().unwrap_or(""), spec, version)
                != Some(true)
            {
                return false;
            }
        }
    }
    found
}

pub fn advice(ctx: &Value, model: Option<&Value>) -> Value {
    let mut fixes = vec![];
    let mut add = |name: &str, version: &str| {
        if fixes.len() < 10
            && pin(ctx, name, version)
            && !fixes.iter().any(|v: &Value| v["name"] == name)
        {
            fixes.push(json!({"name":name,"version":version}))
        }
    };
    if let Some(items) = model.and_then(|v| v["fixes"].as_array()) {
        for item in items {
            if let (Some(name), Some(v)) = (item["name"].as_str(), item["version"].as_str()) {
                add(name, v)
            }
        }
    }
    let issues = &ctx["issues"];
    for d in issues.as_array().into_iter().flatten() {
        if let Some(v) = d["locked"].as_str().or_else(|| d["declared"].as_str()) {
            add(d["name"].as_str().unwrap_or(""), v.trim_start_matches('='))
        }
    }
    let summary = model
        .and_then(|v| v["summary"].as_str())
        .filter(|s| !s.trim().is_empty() && !sensitive(s))
        .map(|s| s.chars().take(4000).collect::<String>())
        .unwrap_or_else(|| {
            if ctx["compatible"] == false {
                "运行时不符合项目要求，请先切换到兼容版本再复查依赖。".into()
            } else if ctx["complete"] != true {
                "本地索引不完整，请先确认解释器和安装目录。".into()
            } else if issues.as_array().is_some_and(Vec::is_empty) {
                "当前索引未发现可报告的版本冲突。".into()
            } else if fixes.is_empty() {
                "请核对上游依赖约束与锁文件，当前证据不足以直接指定修复版本。".into()
            } else {
                "可优先恢复符合声明的锁定版本或精确版本，预览后检查引入路径和风险。".into()
            }
        });
    json!({"summary":summary,"fixes":fixes,"issues":issues})
}

pub(crate) fn safe_name(name: &str) -> bool {
    PACKAGE.is_match(name) && !sensitive(name)
}
pub(crate) fn summary(env: &Value) -> Value {
    let runtime = &env["runtime"];
    let mut issues = vec![];
    for d in runtime["diagnostics"].as_array().into_iter().flatten() {
        let Some(name) = d["name"].as_str() else {
            continue;
        };
        if d["code"] != "runtime" && !safe_name(name) {
            continue;
        }
        let package = &env["packages"][name];
        issues.push(json!({"code":d["code"],"name":name,"parent":d["parent"].as_str().filter(|p|safe_name(p)),
            "constraint":version(&d["spec"]),"declared":version(&package["declared"]),"locked":version(&package["locked"]),"installed":version(&package["installed"])}));
        if issues.len() == 60 {
            break;
        }
    }
    json!({"kind":runtime["kind"],"version":version(&runtime["version"]),"requirement":version(&runtime["requirement"]),
        "compatible":runtime["compatible"],"complete":runtime["complete"],"packageCount":env["packages"].as_object().map(|m|m.len()),"issues":issues})
}
