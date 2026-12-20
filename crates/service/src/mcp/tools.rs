use super::*;
use std::collections::BTreeSet;

const PROJECTS: &str = "firem_list_projects";
const PROJECT: &str = "firem_get_project";
const ENVS: &str = "firem_list_environments";
const PACKAGES: &str = "firem_list_dependencies";
const DIAGNOSE: &str = "firem_diagnose_dependencies";
const TOOLS: [(&str, &str); 5] = [
    (
        PROJECTS,
        "列出此客户端已授权项目，返回项目 UUID、名称、休眠状态和组件数量。",
    ),
    (PROJECT, "按项目 UUID 查询组件和技术栈。"),
    (
        ENVS,
        "列出项目的缓存环境及检查时间。空列表表示暂无环境索引，可在桌面重新检查。",
    ),
    (
        PACKAGES,
        "查询指定环境的已声明、锁定和安装版本。只读缓存，可按包名筛选。",
    ),
    (
        DIAGNOSE,
        "查询指定环境的版本冲突与本地修复建议。仅分析缓存，最多返回 60 条诊断。",
    ),
];
pub(super) fn name(raw: &str) -> &'static str {
    TOOLS
        .iter()
        .find(|t| t.0 == raw)
        .map(|t| t.0)
        .unwrap_or("unknown_tool")
}
fn restricted(tool: &str) -> bool {
    matches!(tool, PACKAGES | DIAGNOSE)
}
pub(super) fn catalog(deps: bool) -> Value {
    let tools:Vec<_>=TOOLS.iter().filter(|t|deps||!restricted(t.0)).map(|&(name,description)|{
        let mut props=json!({});
        let mut required=vec![];
        if name!=PROJECTS{
            props["projectId"]=json!({"type":"string","description":"firem_list_projects 返回的 id"});
            required.push("projectId")
        }
        if restricted(name){
            props["environmentId"]=json!({"type":"string","description":"firem_list_environments 返回的 id"});
            required.push("environmentId");
        }
        if matches!(name,PACKAGES|PROJECTS){props["query"]=json!({"type":"string","maxLength":100})}
        if name!=DIAGNOSE{
            props["offset"]=json!({"type":"integer","minimum":0,"default":0});
            props["limit"]=json!({"type":"integer","minimum":1,"maximum":100,"default":50});
        }
        json!({"name":name,"description":description,
            "inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false},
            "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}})
    }).collect();
    json!({"tools":tools})
}

fn label(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    if name == "." {
        "工作区根目录".into()
    } else if context::sensitive(name) || name.chars().any(char::is_control) || name.len() > 150 {
        "已隐藏".into()
    } else {
        name.into()
    }
}
fn key(parts: &[&str]) -> String {
    hash(&json!(parts).to_string())[..32].to_string()
}
fn page(args: &Value, items: impl Iterator<Item = Value>) -> Result<Value> {
    let number = |k: &str, default: u64| {
        args.get(k)
            .map_or(Ok(default), |v| v.as_u64().ok_or(INVALID))
    };
    let offset = usize::try_from(number("offset", 0)?).map_err(|_| INVALID)?;
    let limit = number("limit", 50)?;
    if !(1..=100).contains(&limit) {
        return Err(INVALID);
    }
    let mut items: Vec<_> = items.skip(offset).take(limit as usize + 1).collect();
    let next = if items.len() > limit as usize {
        items.pop();
        Some(offset + limit as usize)
    } else {
        None
    };
    Ok(json!({"cached":true,"items":items,"nextOffset":next}))
}

pub(super) fn query(
    db: &Connection,
    workspace: &str,
    client: &str,
    deps: bool,
    tool: &str,
    args: &Value,
    project: Option<&str>,
) -> Result<Value> {
    if restricted(tool) && !deps {
        return Err(DENIED);
    }
    let schema = catalog(deps);
    let def = schema["tools"]
        .as_array()
        .ok_or(STORAGE)?
        .iter()
        .find(|t| t["name"] == tool)
        .ok_or(NO_TOOL)?;
    if args
        .as_object()
        .ok_or(INVALID)?
        .keys()
        .any(|k| def["inputSchema"]["properties"].get(k).is_none())
    {
        return Err(INVALID);
    }
    let filter = match args.get("query") {
        None => String::new(),
        Some(Value::String(s)) if s.chars().count() <= 100 => s.to_lowercase(),
        _ => return Err(INVALID),
    };
    if tool == PROJECTS {
        let mut stmt = db
            .prepare(
                "SELECT p.id,p.directory,count(*),max(c.checked_at),
          EXISTS(SELECT 1 FROM sleeping WHERE project=p.id)
          FROM projects p JOIN components c ON p.id=c.project_id JOIN mcp_grants g ON g.project=p.id
          WHERE p.workspace=? AND g.client=? GROUP BY p.id ORDER BY p.directory",
            )
            .map_err(|_| STORAGE)?;
        let rows = stmt
            .query_map([workspace, client], |r| {
                Ok(json!({"id":r.get::<_,String>(0)?,
                    "name":label(&r.get::<_,String>(1)?),"componentCount":r.get::<_,i64>(2)?,
                    "importedAt":r.get::<_,i64>(3)?,"sleeping":r.get::<_,bool>(4)?
                }))
            })
            .map_err(|_| STORAGE)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| STORAGE)?;
        return page(
            args,
            rows.into_iter().filter(|p| {
                p["name"]
                    .as_str()
                    .unwrap_or("")
                    .to_lowercase()
                    .contains(&filter)
            }),
        );
    }
    let id = project.ok_or(INVALID)?;
    if tool == PROJECT {
        let mut stmt=db.prepare("SELECT directory,evidence,checked_at FROM components WHERE project_id=? ORDER BY directory").map_err(|_|STORAGE)?;
        let components=stmt.query_map([id],|r|{
            let directory:String=r.get(0)?;
            let data:Value=serde_json::from_str(&r.get::<_,String>(1)?).map_err(|_|rusqlite::Error::InvalidQuery)?;
            let kinds=data.as_object().ok_or(rusqlite::Error::InvalidQuery)?.keys().collect::<BTreeSet<_>>();
            Ok(json!({"id":key(&[id,&directory]),"name":label(&directory),"kinds":kinds,"importedAt":r.get::<_,i64>(2)?}))
        }).map_err(|_|STORAGE)?.collect::<rusqlite::Result<Vec<_>>>().map_err(|_|STORAGE)?;
        let mut result = page(args, components.into_iter())?;
        result["projectId"] = json!(id);
        return Ok(result);
    }
    // The base grant reads only summary fields, never a package record or the runtime notes.
    let mut stmt = db
        .prepare(
            "SELECT e.id,e.directory,e.checked_at,
         json_extract(details,'$.kind'),json_extract(details,'$.scope'),
         json_extract(details,'$.version'),json_extract(details,'$.requirement'),
         json_extract(details,'$.compatible'),json_extract(details,'$.complete'),
         (SELECT count(*) FROM dependencies WHERE environment_id=e.id)
         FROM environments e WHERE project_id=? ORDER BY e.directory,e.id",
        )
        .map_err(|_| STORAGE)?;
    let mut checked = None;
    let rows = stmt
        .query_map([id], |r| {
            let dir: String = r.get(1)?;
            let scope: String = r.get(4)?;
            let timestamp = r.get::<_, i64>(2)?;
            checked = Some(timestamp);
            let version = json!(r.get::<_, Option<String>>(5)?);
            let requirement = json!(r.get::<_, Option<String>>(6)?);
            let env_id = key(&[id, &dir, &scope]);
            let row = json!({
                "id":env_id, "componentId":key(&[id,&dir]), "component":label(&dir),
                "kind":r.get::<_,String>(3)?, "scope":scope, "checkedAt":timestamp,
                "version":context::version(&version),"requirement":context::version(&requirement),
                "compatible":r.get::<_,Option<bool>>(7)?, "complete":r.get::<_,bool>(8)?,
                "packageCount":r.get::<_,i64>(9)?
            });
            Ok((r.get::<_, i64>(0)?, row))
        })
        .map_err(|_| STORAGE)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| STORAGE)?;
    if tool == ENVS {
        let mut result = page(args, rows.into_iter().map(|(_, v)| v))?;
        result["projectId"] = json!(id);
        result["checkedAt"] = json!(checked);
        return Ok(result);
    }
    let target = args["environmentId"].as_str().ok_or(INVALID)?;
    let (index, env) = rows
        .into_iter()
        .find(|(_, v)| v["id"] == target)
        .ok_or(DENIED)?;
    let mut stmt=db.prepare("SELECT name,declared,locked,installed,status FROM dependencies WHERE environment_id=? ORDER BY name").map_err(|_|STORAGE)?;
    let records = stmt
        .query_map([index], |r| {
            let name: String = r.get(0)?;
            let versions = json!({
                "declared":r.get::<_,Option<String>>(1)?,
                "locked":r.get::<_,Option<String>>(2)?,
                "installed":r.get::<_,Option<String>>(3)?,
                "status":r.get::<_,String>(4)?
            });
            Ok((name, versions))
        })
        .map_err(|_| STORAGE)?
        .collect::<rusqlite::Result<serde_json::Map<_, _>>>()
        .map_err(|_| STORAGE)?;
    let mut result = if tool == PACKAGES {
        let items=records.iter()
            .filter(|(name,_)|context::safe_name(name)&&name.to_lowercase().contains(&filter))
            .map(|(name,p)|json!({
                "name":name,"declared":context::version(&p["declared"]),
                "locked":context::version(&p["locked"]),"installed":context::version(&p["installed"]),
                "status":p["status"]
            }));
        page(args, items)?
    } else {
        let raw: String = db
            .query_row(
                "SELECT details FROM environments WHERE id=?",
                [index],
                |r| r.get(0),
            )
            .map_err(|_| STORAGE)?;
        let runtime: Value = serde_json::from_str(&raw).map_err(|_| STORAGE)?;
        let truncated = runtime["diagnostics"]
            .as_array()
            .is_some_and(|a| a.len() > 60);
        let mut input = json!({});
        input["runtime"] = runtime;
        input["packages"] = Value::Object(records);
        let mut advice = context::advice(&context::summary(&input), None);
        advice["truncated"] = json!(truncated);
        advice
    };
    result["cached"] = json!(true);
    result["environmentId"] = json!(target);
    result["checkedAt"] = env["checkedAt"].clone();
    Ok(result)
}
