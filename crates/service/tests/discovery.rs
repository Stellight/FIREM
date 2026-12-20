use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
use uuid::Uuid;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("data")).unwrap();
        fs::create_dir(dir.join("work")).unwrap();
        Self(dir)
    }
    fn file(&self, name: &str) {
        let path = self.0.join("work").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "open('executed','w').close()").unwrap();
    }
    fn run(&self, requests: &[Value]) -> Vec<Value> {
        self.run_at("work", requests)
    }
    fn run_at(&self, workspace: &str, requests: &[Value]) -> Vec<Value> {
        let mut child = Command::new(env!("CARGO_BIN_EXE_firem-service"))
            .current_dir(&self.0)
            .args([workspace, "data"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        for (i, r) in requests.iter().enumerate() {
            let params = if r[1].is_object() {
                r[1].clone()
            } else {
                json!({"components":r[1]})
            };
            let msg = json!({"jsonrpc":"2.0","id":i,"method":r[0],"params":params});
            writeln!(input, "{msg}").unwrap();
        }
        drop(input);
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let replies: Vec<Value> = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(replies.len(), requests.len());
        for (i, r) in replies.iter().enumerate() {
            assert_eq!(r["id"], i);
        }
        replies
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn preview_select_regroup_and_restart() {
    let f = Fixture::new();
    for file in [
        "app/.git/HEAD",
        "app/api/pyproject.toml",
        "app/api/Dockerfile",
        "app/api/src/main.py",
        "app/web/package.json",
        "app/web/node_modules/pkg/package.json",
        "app/build/a.csproj",
        "app/sub/.git",
        "app/sub/CMakeLists.txt",
        "app/旧脚本/run.py",
        "env/pyvenv.cfg",
        "env/lib/package.json",
        "other/a.csproj",
    ] {
        f.file(file);
    }
    let import = json!(["v1.import",[{"directory":"app/api","project":"app"},{"directory":"app/web","project":"app/web"}]]);
    let rows = f.run(&[
        json!(["v1.scan"]),
        json!(["v1.list"]),
        import.clone(),
        json!(["v1.list"]),
    ]);
    let preview = &rows[0]["result"]["components"];
    assert_eq!(preview.as_array().unwrap().len(), 5);
    assert_eq!(
        preview[0]["evidence"],
        json!({"Python":["pyproject.toml"],"Docker":["Dockerfile"]})
    );
    assert_eq!(preview[1]["project"], "app/sub");
    assert_eq!(preview[2]["project"], "app");
    assert_eq!(preview[3]["evidence"]["Python"][0], "run.py");
    assert_eq!(preview[4]["evidence"][".NET"][0], "a.csproj");
    assert_eq!(rows[1]["result"]["components"], json!([]));
    assert_eq!(rows[2]["result"]["imported"], 2);
    let saved = &rows[3]["result"]["components"];
    assert_eq!(saved.as_array().unwrap().len(), 2);
    assert_ne!(saved[0]["id"], saved[1]["id"]);
    assert_eq!(saved[1]["project"], "app/web");
    let again = f.run(&[json!(["v1.list"]), import, json!(["v1.list"])]);
    assert_eq!(again[0]["result"]["cached"], true);
    assert_eq!(again[0]["result"]["components"], *saved);
    assert_eq!(again[2]["result"]["components"][0]["id"], saved[0]["id"]);
    assert!(!f.0.join("executed").exists());
    let scripts = f.0.join("work/app/旧脚本");
    assert_eq!(fs::read_dir(&scripts).unwrap().count(), 1);
    assert_eq!(
        fs::read_to_string(scripts.join("run.py")).unwrap(),
        "open('executed','w').close()"
    );
}

#[test]
fn invalid_selection_is_atomic() {
    let f = Fixture::new();
    f.file("a/package.json");
    f.file("b/main.py");
    f.run(&[json!(["v1.scan"])]);
    fs::remove_file(f.0.join("work/b/main.py")).unwrap();
    for path in ["b", "../data", "a"] {
        let result=f.run(&[json!(["v1.import",[{"directory":"a","project":"a"},{"directory":path,"project":path}]]),json!(["v1.list"])]);
        assert_eq!(result[0]["error"]["code"], -32003);
        assert_eq!(result[1]["result"]["components"], json!([]));
    }
}

#[test]
fn project_metadata_environment_and_safe_removal() {
    let f = Fixture::new();
    for file in [
        "app/.git/HEAD",
        "app/api/main.py",
        "app/api/.venv/pyvenv.cfg",
        "app/web/package.json",
        "app/web/pnpm-lock.yaml",
        "other/package.json",
    ] {
        f.file(file)
    }
    let cfg = f.0.join("work/app/api/.venv/pyvenv.cfg");
    fs::write(&cfg, "version = 3.12.5").unwrap();
    fs::write(
        f.0.join("work/app/web/package.json"),
        r#"{"engines":{"node":">=20"},"packageManager":"pnpm@9"}"#,
    )
    .unwrap();
    let import = json!(["v1.import",[{"directory":"app/api","project":"app"},{"directory":"app/web","project":"app"},{"directory":"other","project":"other"}]]);
    let saved = f.run(&[import.clone(), json!(["v1.list"])]);
    let id = saved[1]["result"]["components"][0]["id"].as_str().unwrap();
    let responses = f.run(&[
        json!(["v1.update",{"id":id,"favorite":true,"tags":[" 项目 ","项目","工具"]}]),
        json!(["v1.update",{"id":id,"tags":[""]}]),
        json!(["v1.open",{"id":id,"directory":"../outside"}]),
        json!(["v1.open",{"id":id,"directory":"other"}]),
        json!(["v1.remove",{"id":id}]),
        import,
        json!(["v1.inspect",{"id":id}]),
    ]);
    assert_eq!(responses[0]["result"]["updated"], true);
    for response in &responses[1..5] {
        assert_eq!(response["error"]["code"], -32602)
    }
    let reports = &responses[6]["result"]["components"];
    assert_eq!(
        reports[0]["observations"][0]["findings"][0],
        ".venv/pyvenv.cfg · Python 3.12.5"
    );
    assert_eq!(reports[1]["observations"][0]["verified"], false);
    assert_eq!(
        reports[1]["observations"][0]["findings"][0],
        "package.json · engines.node · >=20"
    );
    let result = f.run(&[
        json!(["v1.list"]),
        json!(["v1.remove",{"id":id,"confirm":true}]),
        json!(["v1.inspect",{"id":id}]),
        json!(["v1.list"]),
    ]);
    let entries = &result[0]["result"]["components"];
    for i in 0..2 {
        assert_eq!(entries[i]["id"], id);
        assert_eq!(entries[i]["tags"], json!(["项目", "工具"]));
        assert_eq!(entries[i]["favorite"], true);
    }
    assert_eq!(entries[2]["favorite"], false);
    assert_eq!(result[1]["result"]["removed"], true);
    assert_eq!(result[2]["error"]["code"], -32004);
    assert_eq!(
        result[3]["result"]["components"].as_array().unwrap().len(),
        1
    );
    assert_eq!(fs::read_to_string(cfg).unwrap(), "version = 3.12.5");
    assert_eq!(
        fs::read_to_string(f.0.join("work/app/api/main.py")).unwrap(),
        "open('executed','w').close()"
    );
    assert!(!f.0.join("executed").exists());
}

#[test]
fn upgrade_keeps_identity_and_backup() {
    let f = Fixture::new();
    let db = rusqlite::Connection::open(f.0.join("data/firem.sqlite")).unwrap();
    db.execute_batch(include_str!("../src/001.sql")).unwrap();
    db.execute(
        "INSERT INTO projects VALUES('old',?1,'api')",
        [f.0.join("work").canonicalize().unwrap().to_str().unwrap()],
    )
    .unwrap();
    db.execute_batch(
        "INSERT INTO components(project_id,directory,evidence) VALUES('old','api','{}')",
    )
    .unwrap();
    drop(db);
    let result = f.run(&[json!(["v1.list"])]);
    let item = &result[0]["result"]["components"][0];
    assert_eq!(item["id"], "old");
    assert_eq!(item["tags"], json!([]));
    let backup = fs::read_dir(f.0.join("data"))
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("firem-v1-"))
        .unwrap();
    let old = rusqlite::Connection::open(backup.path()).unwrap();
    assert_eq!(
        old.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))
            .unwrap(),
        1
    );
}
#[test]
fn inspect_multi_ecosystem_configuration_without_execution() {
    let f = Fixture::new();
    for (file, content) in [
        ("pyproject.toml", "[project]\nrequires-python = '>=3.11'"),
        ("CMakeLists.txt", "cmake_minimum_required(VERSION 3.20)"),
        ("global.json", r#"{"sdk":{"version":"8.0.101"}}"#),
        ("app.csproj", "<Project/>"),
        ("Dockerfile", "FROM alpine:3.20\nRUN echo test"),
    ] {
        fs::write(f.0.join("work").join(file), content).unwrap()
    }
    let result = f.run(&[
        json!(["v1.import",[{"directory":".","project":"."}]]),
        json!(["v1.list"]),
    ]);
    let id = &result[1]["result"]["components"][0]["id"];
    let check = f.run(&[json!(["v1.inspect",{"id":id}])]);
    let observations = check[0]["result"]["components"][0]["observations"]
        .as_array()
        .unwrap();
    for (kind, suffix) in [
        ("Python", ">=3.11"),
        ("Docker", "alpine:3.20"),
        (".NET", "8.0.101"),
        ("C/C++", "3.20)"),
    ] {
        let info = observations
            .iter()
            .find(|item| item["kind"] == kind)
            .unwrap();
        assert!(info["findings"][0].as_str().unwrap().ends_with(suffix));
        assert_eq!(info["verified"], false);
    }
}

fn import_root(f: &Fixture) -> Value {
    let r = f.run(&[
        json!(["v1.import",[{"directory":".","project":"."}]]),
        json!(["v1.list"]),
    ]);
    let id = r[1]["result"]["components"][0]["id"].clone();
    assert!(id.is_string(), "{r:?}");
    id
}

fn put(f: &Fixture, relative: &str, data: &str) {
    let path = f.0.join("work").join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

#[test]
fn python_scopes_cache_and_refresh() {
    let f = Fixture::new();
    put(
        &f,
        "pyproject.toml",
        "[project]\nrequires-python='>=3.11'\ndependencies=['Example_pkg>=2,<3', 'absent==1']",
    );
    put(&f, "requirements.txt", "extra; python_version < '3'\n");
    put(
        &f,
        "uv.lock",
        "[[package]]\nname='example-pkg'\nversion='2.2'\n",
    );
    for (env, v, py) in [(".venv", "2.1", "3.12.5"), ("venv", "1.0", "3.10.1")] {
        put(&f, &format!("{env}/pyvenv.cfg"), &format!("version = {py}"));
        put(
            &f,
            &format!("{env}/Lib/site-packages/example.dist-info/METADATA"),
            &format!("Name: example.pkg\nVersion: {v}\nRequires-Dist: Leaf>=1\n"),
        );
        put(
            &f,
            &format!("{env}/Lib/site-packages/leaf.dist-info/METADATA"),
            "Name: Leaf\nVersion: 1.0",
        );
    }
    let id = import_root(&f);
    let inspect = json!(["v1.inspect",{"id":id}]);
    let cache = json!(["v1.dependencies",{"id":id}]);
    let r = f.run(&[inspect.clone()]);
    let envs = &r[0]["result"]["environments"];
    assert_eq!(envs.as_array().unwrap().len(), 2);
    assert_eq!(envs[0]["runtime"]["compatible"], true);
    assert_eq!(envs[1]["runtime"]["compatible"], false);
    assert_eq!(envs[0]["packages"]["example-pkg"]["status"], "lockMismatch");
    assert_eq!(envs[1]["packages"]["example-pkg"]["status"], "mismatch");
    assert_eq!(envs[0]["packages"]["absent"]["status"], "missing");
    assert_eq!(envs[0]["packages"]["extra"]["status"], "unknown");
    assert_eq!(envs[0]["packages"]["leaf"]["via"], json!(["example-pkg"]));
    put(
        &f,
        ".venv/Lib/site-packages/example.dist-info/METADATA",
        "Name: Example-pkg\nVersion: 2.2",
    );
    let r = f.run(&[cache.clone(), inspect, cache]);
    assert_eq!(r[0]["result"]["environments"], *envs);
    assert_eq!(
        r[1]["result"]["environments"][0]["packages"]["example-pkg"]["status"],
        "match"
    );
    assert_eq!(
        r[1]["result"]["environments"],
        r[2]["result"]["environments"]
    );
    assert_eq!(r[2]["result"]["cached"], true);
}

#[test]
fn npm_versions_nested_and_incomplete() {
    let f = Fixture::new();
    put(
        &f,
        "package.json",
        r#"{"engines":{"node":">=18"},"dependencies":{"@demo/core":"^2.0.0","missing":"^1","other":"~1.0.0","tag":"latest"},"scripts":{"install":"never-run"}}"#,
    );
    put(
        &f,
        "package-lock.json",
        r#"{"packages":{"node_modules/@demo/core":{"version":"2.1.0"},"node_modules/@demo/core/node_modules/child":{"version":"1.0.0"}}}"#,
    );
    let id = import_root(&f);
    let inspect = json!(["v1.inspect",{"id":id}]);
    let r = f.run(&[inspect.clone()]);
    assert_eq!(
        r[0]["result"]["environments"][0]["packages"]["missing"]["status"],
        "unknown"
    );
    put(
        &f,
        "node_modules/@demo/core/package.json",
        r#"{"version":"2.2.0","dependencies":{"child":"1"}}"#,
    );
    put(
        &f,
        "node_modules/@demo/core/node_modules/child/package.json",
        r#"{"version":"1.0.0"}"#,
    );
    put(
        &f,
        "node_modules/other/package.json",
        r#"{"version":"2.2.0"}"#,
    );
    put(
        &f,
        "node_modules/tag/package.json",
        r#"{"version":"1.0.0"}"#,
    );
    let r = f.run(&[inspect.clone()]);
    let pkgs = &r[0]["result"]["environments"][0]["packages"];
    assert_eq!(pkgs["@demo/core"]["status"], "lockMismatch");
    assert_eq!(
        pkgs["@demo/core/node_modules/child"]["via"],
        json!(["@demo/core"])
    );
    assert_eq!(pkgs["@demo/core/node_modules/child"]["status"], "match");
    assert_eq!(pkgs["missing"]["status"], "missing");
    assert_eq!(pkgs["other"]["status"], "mismatch");
    assert_eq!(pkgs["tag"]["status"], "unknown");
    put(&f, "node_modules/broken/package.json", "{");
    let r = f.run(&[inspect]);
    assert_eq!(
        r[0]["result"]["environments"][0]["packages"]["missing"]["status"],
        "unknown"
    );
}

#[test]
fn pnpm_lock_and_reimport_invalidation() {
    let f = Fixture::new();
    put(
        &f,
        "package.json",
        r#"{"devDependencies":{"test-pkg":"^1.0.0"}}"#,
    );
    put(&f,"pnpm-lock.yaml","importers:\n  .:\n    devDependencies:\n      test-pkg:\n        version: 1.2.3(peer@1.0.0)\n");
    put(
        &f,
        "node_modules/test-pkg/package.json",
        r#"{"version":"1.2.3"}"#,
    );
    let id = import_root(&f);
    let r = f.run(&[json!(["v1.inspect",{"id":id}])]);
    let p = &r[0]["result"]["environments"][0]["packages"]["test-pkg"];
    assert_eq!(p["locked"], "1.2.3");
    assert_eq!(p["status"], "match");
    assert_eq!(import_root(&f), id);
    let r = f.run(&[json!(["v1.dependencies",{"id":id}])]);
    assert_eq!(r[0]["result"]["environments"], json!([]));
}

#[cfg(windows)]
fn remove_preview(id: &Value, name: &str) -> Value {
    json!(["v1.preview",{"id":id,"scope":"node_modules","directory":".","changes":[{"name":name,"version":null}]}])
}

#[cfg(windows)]
#[test]
fn reject_stale_replay_and_guarded_restore() {
    let f = Fixture::new();
    put(&f, "package.json", r#"{"dependencies":{"alpha":"^1.0.0"}}"#);
    put(
        &f,
        "node_modules/alpha/package.json",
        r#"{"name":"alpha","version":"1.2.0"}"#,
    );
    let id = import_root(&f);
    let preview = remove_preview(&id, "alpha");
    let token = || f.run(&[preview.clone()])[0]["result"]["planId"].clone();
    let decide = |plan: &Value, approve: bool| json!(["v1.decide",{"id":id,"planId":plan,"approve":approve}]);
    let package = f.0.join("work/node_modules/alpha/package.json");
    let first = token();
    let r = f.run(&[decide(&first, false), decide(&first, true)]);
    assert_eq!(r[0]["result"]["status"], "rejected");
    assert_eq!(r[1]["error"]["code"], -32101);
    assert!(package.exists());
    let stale = token();
    put(&f, "package-lock.json", "{}");
    assert_eq!(f.run(&[decide(&stale, true)])[0]["error"]["code"], -32101);
    assert!(package.exists());
    let approved = token();
    let r = f.run(&[
        decide(&approved, true),
        decide(&approved, true),
        json!(["v1.history",{"id":id}]),
    ]);
    assert_eq!(r[0]["result"]["status"], "applied", "{r:?}");
    assert_eq!(r[1]["error"]["code"], -32101);
    assert_eq!(r[2]["result"]["items"][0]["status"], "applied");
    assert!(!package.exists());
    let restore = json!(["v1.restore",{"id":id,"planId":approved,"approve":true}]);
    put(&f, "node_modules/external.txt", "new");
    assert_eq!(f.run(&[restore.clone()])[0]["error"]["code"], -32101);
    assert!(f.0.join("work/node_modules/external.txt").exists());
    fs::remove_file(f.0.join("work/node_modules/external.txt")).unwrap();
    assert_eq!(f.run(&[restore])[0]["result"]["status"], "restored");
    assert_eq!(
        fs::read_to_string(package).unwrap(),
        r#"{"name":"alpha","version":"1.2.0"}"#
    );
}

#[cfg(windows)]
#[test]
fn incoming_constraints_block_removal_and_combined_plan_rechecks() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    put(
        &f,
        "node_modules/a/package.json",
        r#"{"name":"a","version":"1.0.0","dependencies":{"b":"^2"}}"#,
    );
    put(
        &f,
        "node_modules/b/package.json",
        r#"{"name":"b","version":"1.1.0"}"#,
    );
    let id = import_root(&f);
    let r = f.run(&[
        json!(["v1.inspect",{"id":id}]),
        remove_preview(&id, "b"),
        remove_preview(&id, "../b"),
    ]);
    assert_eq!(
        r[0]["result"]["environments"][0]["runtime"]["diagnostics"][0]["code"],
        "conflict"
    );
    assert!(!r[1]["result"]["blockers"].as_array().unwrap().is_empty());
    assert_eq!(r[2]["error"]["code"], -32602);
    let blocked = &r[1]["result"]["planId"];
    let r=f.run(&[json!(["v1.decide",{"id":id,"planId":blocked,"approve":true}]),json!(["v1.preview",{"id":id,"scope":"node_modules","directory":".","changes":[{"name":"b","version":null},{"name":"a","version":null}]}])]);
    assert_eq!(r[0]["error"]["code"], -32602);
    assert_eq!(r[1]["result"]["blockers"], json!([]));
    let token = &r[1]["result"]["planId"];
    let r = f.run(&[json!(["v1.decide",{"id":id,"planId":token,"approve":true}])]);
    assert_eq!(r[0]["result"]["status"], "applied");
    assert!(!f.0.join("work/node_modules/b").exists());
}

#[cfg(windows)]
#[test]
fn unsafe_record_fails_in_staging_and_keeps_original() {
    let f = Fixture::new();
    put(&f, "requirements.txt", "demo>=1");
    put(&f, ".venv/pyvenv.cfg", "version = 3.13.0");
    put(
        &f,
        ".venv/Lib/site-packages/demo.dist-info/METADATA",
        "Name: demo\nVersion: 1.0",
    );
    put(
        &f,
        ".venv/Lib/site-packages/demo.dist-info/RECORD",
        "../../outside,,",
    );
    put(&f, ".venv/outside", "untouched");
    let id = import_root(&f);
    let plan=f.run(&[json!(["v1.preview",{"id":id,"directory":".","scope":".venv","changes":[{"name":"demo","version":null}]}])]);
    let token = &plan[0]["result"]["planId"];
    let result = f.run(&[json!(["v1.decide",{"id":id,"planId":token,"approve":true}])]);
    assert_eq!(result[0]["result"]["status"], "failed");
    assert_eq!(result[0]["result"]["result"]["unchanged"], true);
    let history = f.run(&[json!(["v1.history",{"id":id}])]);
    assert_eq!(history[0]["result"]["items"][0]["result"]["code"], -32106);
    assert_eq!(
        fs::read_to_string(f.0.join("work/.venv/outside")).unwrap(),
        "untouched"
    );
    assert!(f
        .0
        .join("work/.venv/Lib/site-packages/demo.dist-info/METADATA")
        .exists());
}

#[cfg(windows)]
#[test]
fn competing_plans_cannot_both_commit() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    for name in ["left", "right"] {
        put(
            &f,
            &format!("node_modules/{name}/package.json"),
            r#"{"version":"1.0.0"}"#,
        );
    }
    let id = import_root(&f);
    let previews = f.run(&[remove_preview(&id, "left"), remove_preview(&id, "right")]);
    let decisions = previews
        .iter()
        .map(|p| json!(["v1.decide",{"id":id,"planId":p["result"]["planId"],"approve":true}]))
        .collect::<Vec<_>>();
    let replies = std::thread::scope(|scope| {
        let first = scope.spawn(|| f.run(&decisions[..1]));
        let second = scope.spawn(|| f.run(&decisions[1..]));
        [first.join().unwrap(), second.join().unwrap()]
    });
    assert_eq!(
        replies
            .iter()
            .filter(|r| r[0]["result"]["status"] == "applied")
            .count(),
        1
    );
    assert!(replies
        .iter()
        .any(|r| matches!(r[0]["error"]["code"].as_i64(), Some(-32101 | -32102))));
    assert_ne!(
        f.0.join("work/node_modules/left").exists(),
        f.0.join("work/node_modules/right").exists()
    );
}

#[cfg(windows)]
#[test]
fn interrupted_preparation_is_reconciled_and_never_replayed() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    put(
        &f,
        "node_modules/example/package.json",
        r#"{"name":"example","version":"1.0.0"}"#,
    );
    // Keep the service in its copy phase long enough to interrupt it before activation.
    for i in 0..250 {
        put(&f, &format!("node_modules/example/{i}.txt"), "fixture")
    }
    let id = import_root(&f);
    let plan = f.run(&[remove_preview(&id, "example")]);
    let token = plan[0]["result"]["planId"].as_str().unwrap();
    let params = json!({"id":id,"planId":token,"approve":true});
    let req = json!({"jsonrpc":"2.0","id":1,"method":"v1.decide","params":params});
    let mut child = Command::new(env!("CARGO_BIN_EXE_firem-service"))
        .current_dir(&f.0)
        .args(["work", "data"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{req}").unwrap();
    let stage = f.0.join(format!("work/.firem-stage-{token}"));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while !stage.exists() && std::time::Instant::now() < deadline {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    let r = f.run(&[
        json!(["v1.history",{"id":id}]),
        json!(["v1.decide", params]),
    ]);
    let item = &r[0]["result"]["items"][0];
    assert_eq!(item["status"], "interrupted");
    assert_eq!(item["result"]["original"], item["result"]["observed"]);
    assert_eq!(r[1]["error"]["code"], -32101);
    assert!(f.0.join("work/node_modules/example/package.json").exists());
}

#[cfg(windows)]
fn snapshot(f: &Fixture, id: &Value, scope: &str, mut args: Value) -> Value {
    args["id"] = id.clone();
    args["scope"] = json!(scope);
    args["directory"] = json!(".");
    f.run(&[json!(["v1.snapshot", args])]).remove(0)
}

#[cfg(windows)]
#[test]
fn snapshots_restore_missing_tree_and_compare_without_touching_sources() {
    let f = Fixture::new();
    put(&f, "requirements.txt", "demo==1.0");
    put(&f, ".venv/pyvenv.cfg", "version = 3.12.4");
    put(
        &f,
        ".venv/Lib/site-packages/demo.dist-info/METADATA",
        "Name: demo\nVersion: 1.0",
    );
    put(&f, ".venv/Scripts/activate", "sample");
    fs::create_dir(f.0.join("work/.venv/empty")).unwrap();
    let bytes = vec![173; 1048591];
    fs::write(f.0.join("work/.venv/测试.bin"), &bytes).unwrap();
    let id = import_root(&f);
    let api = |args| snapshot(&f, &id, ".venv", args);
    let first = api(json!({"action":"save","name":"基线"}));
    let key = first["result"]["snapshotId"].as_str().unwrap();
    put(&f, "requirements.txt", "demo==2.0");
    put(
        &f,
        ".venv/Lib/site-packages/demo.dist-info/METADATA",
        "Name: demo\nVersion: 2.0",
    );
    put(&f, ".venv/extra.txt", "new");
    let second = api(json!({"action":"save","name":"升级后"}));
    let diff = api(json!({"action":"compare","from":key,"to":second["result"]["snapshotId"]}));
    assert_eq!(
        diff["result"]["packages"][0],
        json!({"name":"demo","from":"1.0","to":"2.0"})
    );
    assert_eq!(diff["result"]["config"][0]["name"], "requirements.txt");
    assert_eq!(diff["result"]["files"].as_array().unwrap().len(), 2);
    let preview = || api(json!({"action":"preview","snapshotId":key}))["result"]["planId"].clone();
    let decide =
        |plan: &Value, ok: bool| api(json!({"action":"decide","planId":plan,"approve":ok}));
    let token = preview();
    assert_eq!(decide(&token, false)["result"]["status"], "rejected");
    assert_eq!(decide(&token, true)["error"]["code"], -32101);
    let token = preview();
    put(&f, ".venv/extra.txt", "external change");
    assert_eq!(decide(&token, true)["error"]["code"], -32101);
    assert_eq!(
        fs::read_to_string(f.0.join("work/.venv/extra.txt")).unwrap(),
        "external change"
    );
    fs::remove_dir_all(f.0.join("work/.venv")).unwrap();
    let token = preview();
    assert_eq!(decide(&token, true)["result"]["verified"], true);
    assert_eq!(decide(&token, true)["error"]["code"], -32101);
    assert_eq!(fs::read(f.0.join("work/.venv/测试.bin")).unwrap(), bytes);
    assert!(f.0.join("work/.venv/empty").is_dir());
    assert_eq!(
        fs::read_to_string(f.0.join("work/.venv/Scripts/activate")).unwrap(),
        "sample"
    );
    assert_eq!(
        fs::read_to_string(f.0.join("work/requirements.txt")).unwrap(),
        "demo==2.0"
    );
    assert_eq!(
        api(json!({"action":"compare","from":key}))["result"]["files"],
        json!([])
    );
}

#[cfg(windows)]
#[test]
fn switch_profiles_saves_departing_state_and_preserves_references() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    put(
        &f,
        "node_modules/a/package.json",
        r#"{"name":"a","version":"1.0.0"}"#,
    );
    let id = import_root(&f);
    let api = |args| snapshot(&f, &id, "node_modules", args);
    let key = api(json!({"action":"save","name":"开发版"}))["result"]["snapshotId"].clone();
    let original = api(json!({"action":"list"}))["result"]["profiles"][0]["id"].clone();
    let testing =
        api(json!({"action":"profile","operation":"copy","profileId":original,"name":"测试"}))
            ["result"]["profileId"]
            .clone();
    assert_eq!(
        api(json!({"action":"profile","operation":"rename","profileId":original,"name":"开发"}))
            ["result"]["profileId"],
        original
    );
    assert_eq!(
        api(json!({"action":"profile","operation":"delete","profileId":original,"confirm":true}))
            ["error"]["code"],
        -32202
    );
    let switch = |profile: &Value| {
        let plan = api(json!({"action":"preview","profileId":profile}));
        let result =
            api(json!({"action":"decide","planId":plan["result"]["planId"],"approve":true}));
        assert_eq!(result["result"]["status"], "restored", "{result}");
    };
    put(&f, "node_modules/a/local", "dev only");
    switch(&testing);
    assert!(!f.0.join("work/node_modules/a/local").exists());
    assert_eq!(
        api(json!({"action":"delete","snapshotId":key,"confirm":true}))["error"]["code"],
        -32202
    );
    put(&f, "node_modules/a/local", "test only");
    switch(&original);
    assert_eq!(
        fs::read_to_string(f.0.join("work/node_modules/a/local")).unwrap(),
        "dev only"
    );
    switch(&testing);
    assert_eq!(
        fs::read_to_string(f.0.join("work/node_modules/a/local")).unwrap(),
        "test only"
    );
    let list = api(json!({"action":"list"}));
    assert_eq!(list["result"]["profiles"][1]["active"], 1);
    assert_eq!(list["result"]["profiles"][0]["name"], "开发");
    assert_eq!(
        api(json!({"action":"delete","snapshotId":key,"confirm":true}))["result"]["deleted"],
        true
    );
    switch(&original);
    assert_eq!(
        fs::read_to_string(f.0.join("work/node_modules/a/local")).unwrap(),
        "dev only"
    );
}

#[cfg(windows)]
#[test]
fn snapshot_auto_dedup_privacy_and_corruption() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    put(
        &f,
        "node_modules/demo/package.json",
        r#"{"version":"1.0.0"}"#,
    );
    put(&f, "node_modules/demo/.env", "token=example");
    let id = import_root(&f);
    let api = |args| snapshot(&f, &id, "node_modules", args);
    assert_eq!(
        api(json!({"action":"save","name":"private"}))["error"]["code"],
        -32203
    );
    fs::remove_file(f.0.join("work/node_modules/demo/.env")).unwrap();
    let manual = api(json!({"action":"save","name":"safe"}))["result"]["snapshotId"].clone();
    assert_eq!(
        api(json!({"action":"automatic","enabled":true}))["result"]["enabled"],
        true
    );
    put(
        &f,
        "node_modules/demo/package.json",
        r#"{"version":"2.0.0"}"#,
    );
    f.run(&[
        json!(["v1.inspect",{"id":id}]),
        json!(["v1.inspect",{"id":id}]),
    ]);
    let history = api(json!({"action":"list"}));
    assert_eq!(history["result"]["snapshots"].as_array().unwrap().len(), 2);
    assert_eq!(history["result"]["snapshots"][0]["kind"], "auto");
    let preview = api(json!({"action":"preview","snapshotId":manual}));
    let vault = rusqlite::Connection::open(f.0.join("data/snapshots.sqlite")).unwrap();
    vault.execute("UPDATE chunks SET body=x'ffff'", []).unwrap();
    drop(vault);
    let res = api(json!({"action":"decide","approve":true,"planId":preview["result"]["planId"]}));
    assert_eq!(res["error"]["code"], -32204);
    assert_eq!(
        fs::read_to_string(f.0.join("work/node_modules/demo/package.json")).unwrap(),
        r#"{"version":"2.0.0"}"#
    );
}

#[cfg(windows)]
#[test]
fn snapshots_keep_fifty_automatic_versions_and_named_references() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    put(
        &f,
        "node_modules/demo/package.json",
        r#"{"version":"1.0.0"}"#,
    );
    let id = import_root(&f);
    let api = |args| snapshot(&f, &id, "node_modules", args);
    let manual = api(json!({"action":"save","name":"起点"}))["result"]["snapshotId"].clone();
    api(json!({"action":"automatic","enabled":true}));
    let mut pinned = Value::Null;
    for n in 1..=53 {
        put(&f, "node_modules/demo/version.txt", &n.to_string());
        let reply = f.run(&[json!(["v1.inspect",{"id":id}])]);
        assert_eq!(reply[0]["result"]["snapshotWarnings"], json!([]));
        if n == 1 {
            pinned = api(json!({"action":"list"}))["result"]["snapshots"][0]["id"].clone();
            let copy = api(
                json!({"action":"profile","operation":"create","snapshotId":pinned,"name":"长期支持"}),
            );
            assert!(copy["result"]["profileId"].is_string());
        }
    }
    let catalog = api(json!({"action":"list"}));
    let all = catalog["result"]["snapshots"].as_array().unwrap();
    assert_eq!(all.len(), 52);
    assert!(all.iter().any(|s| s["id"] == manual));
    assert!(all.iter().any(|s| s["id"] == pinned));
    let preview = api(json!({"action":"preview","snapshotId":pinned}));
    let reply = api(json!({"action":"decide","planId":preview["result"]["planId"],"approve":true}));
    assert_eq!(reply["result"]["verified"], true);
    assert_eq!(
        fs::read_to_string(f.0.join("work/node_modules/demo/version.txt")).unwrap(),
        "1"
    );
}

#[cfg(windows)]
#[test]
fn snapshot_scope_and_new_approval_are_bound_to_the_environment() {
    let f = Fixture::new();
    put(&f, "main.py", "# fixture");
    for env in [".venv", "venv"] {
        put(&f, &format!("{env}/pyvenv.cfg"), "version = 3.12");
        put(&f, &format!("{env}/Lib/site-packages/sample.py"), env);
    }
    let id = import_root(&f);
    let api = |args| snapshot(&f, &id, ".venv", args);
    let key = api(json!({"action":"save","name":"主环境"}))["result"]["snapshotId"].clone();
    assert_eq!(
        snapshot(
            &f,
            &id,
            "venv",
            json!({"action":"preview","snapshotId":key})
        )["error"]["code"],
        -32201
    );
    fs::remove_dir_all(f.0.join("work/.venv/Lib")).unwrap();
    let old = api(json!({"action":"preview","snapshotId":key}));
    let new = api(json!({"action":"preview","snapshotId":key}));
    assert_eq!(
        api(json!({"action":"decide","planId":old["result"]["planId"],"approve":true}))["error"]
            ["code"],
        -32101
    );
    assert_eq!(
        api(json!({"action":"decide","planId":new["result"]["planId"],"approve":true}))["result"]
            ["verified"],
        true
    );
    for env in [".venv", "venv"] {
        assert_eq!(
            fs::read_to_string(f.0.join(format!("work/{env}/Lib/site-packages/sample.py")))
                .unwrap(),
            env
        );
    }
}

#[cfg(windows)]
#[test]
fn resource_plans_recheck_and_protect_links() {
    let f = Fixture::new();
    put(&f, "requirements.txt", "");
    put(&f, "demo.py", "pass");
    let cache = "__pycache__/demo.cpython-312.pyc";
    put(&f, cache, "cache");
    let id = import_root(&f);
    let list = json!(["v1.resources",{"action":"list"}]);
    let preview = json!(["v1.resources",{"action":"preview","operation":"clean","id":id,"items":[{"directory":".","scope":"__pycache__"}]}]);
    let decide = |plan: &Value, approve: bool| json!(["v1.resources",{"action":"decide","planId":plan["result"]["planId"],"approve":approve}]);
    let path = f.0.join("work").join(cache);
    let r = f.run(&[preview.clone()]);
    assert!(r[0]["result"]["planId"].is_string(), "{r:?}");
    put(&f, cache, "other");
    assert!(f.run(&[decide(&r[0], true)])[0]["error"].is_object());
    assert!(path.is_file());
    let link = f.0.join("work/shared");
    fs::hard_link(&path, &link).unwrap();
    let r = f.run(&[list, preview.clone()]);
    let items = r[0]["result"]["projects"][0]["items"].as_array().unwrap();
    assert_eq!(
        items
            .iter()
            .map(|i| i["size"]["unique"].as_u64().unwrap())
            .sum::<u64>(),
        9
    );
    assert!(r[1]["error"].is_object());
    fs::remove_file(link).unwrap();
    let r = f.run(&[preview.clone(), preview]);
    let r = f.run(&[
        decide(&r[0], false),
        decide(&r[0], true),
        decide(&r[1], true),
        decide(&r[1], true),
    ]);
    assert_eq!(r[0]["result"]["status"], "rejected");
    assert!(r[1]["error"].is_object() && r[3]["error"].is_object());
    assert_eq!(r[2]["result"]["status"], "clean", "{r:?}");
    assert!(!path.exists() && f.0.join("work/demo.py").is_file());
}

#[cfg(windows)]
#[test]
fn project_sleep_protects_images_and_wakes_without_overwrite() {
    let f = Fixture::new();
    put(&f, "requirements.txt", "");
    put(&f, ".venv/pyvenv.cfg", "version = 3.12.0");
    put(&f, ".venv/Lib/site-packages/test.py", "pass");
    put(&f, "package.json", "{}");
    let package = "node_modules/demo/package.json";
    put(&f, package, r#"{"name":"demo","version":"1.0.0"}"#);
    let id = import_root(&f);
    let preview = |op: &str| json!(["v1.resources",{"action":"preview","operation":op,"id":id}]);
    let execute = |op: &str| {
        let r = f.run(&[preview(op)]);
        assert_eq!(
            r[0]["result"]["items"].as_array().map(Vec::len),
            Some(2),
            "{r:?}"
        );
        let token = &r[0]["result"]["planId"];
        let checked = f.run(&[json!(["v1.resources",{"action":"review","id":id,"planId":token}])]);
        assert_eq!(checked[0]["result"]["items"], r[0]["result"]["items"]);
        let r=f.run(&[json!(["v1.resources",{"action":"decide","id":id,"planId":token,"approve":true,"includeInspection":true,"summaryOnly":true}])]);
        assert_eq!(r[0]["result"]["verified"], true, "{r:?}");
        if op == "wake" {
            let envs = r[0]["result"]["inspection"]["environments"]
                .as_array()
                .unwrap();
            assert_eq!(envs.len(), 2);
            assert!(envs
                .iter()
                .all(|e| e.get("packages").is_none() && e["packageCount"].is_number()));
        }
    };
    execute("sleep");
    let base = f.0.join("work");
    assert!(
        !base.join(".venv").exists()
            && !base.join("node_modules").exists()
            && base.join("package.json").exists()
    );
    let r = f.run(&[
        json!(["v1.remove",{"id":id,"confirm":true}]),
        json!(["v1.resources",{"action":"list"}]),
    ]);
    assert_eq!(r[0]["error"]["code"], -32301);
    assert_eq!(r[1]["result"]["projects"][0]["sleeping"], true);
    put(&f, "node_modules/local", "keep");
    assert!(f.run(&[preview("wake")])[0]["error"].is_object());
    assert!(base.join("node_modules/local").is_file());
    fs::rename(base.join("node_modules"), base.join("local")).unwrap();
    execute("wake");
    assert_eq!(
        fs::read_to_string(base.join(".venv/Lib/site-packages/test.py")).unwrap(),
        "pass"
    );
    assert!(base.join(package).is_file());
}

#[cfg(windows)]
#[test]
fn only_reviewed_local_dependency_caches_are_cleanable() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    put(&f, "node_modules/.cache/webpack/dev/index.pack", "pack");
    let entry = format!(".npm/_cacache/index-v5/ab/cd/{}", "0".repeat(60));
    put(&f, &entry, "payload");
    put(&f, ".npm/_cacache/volumes/keep.txt", "must survive");
    let id = import_root(&f);
    let preview = json!(["v1.resources",{"action":"preview","operation":"clean","id":id,"items":[{"directory":".","scope":".npm/_cacache"},{"directory":".","scope":"node_modules/.cache/webpack"}]}]);
    assert!(f.run(&[preview.clone()])[0]["error"].is_object());
    put(&f, ".npmrc", "cache=./.npm");
    assert!(f.run(&[preview.clone()])[0]["error"].is_object());
    let base = f.0.join("work");
    fs::rename(base.join(".npm/_cacache/volumes"), base.join("volumes")).unwrap();
    let r = f.run(&[preview]);
    assert!(r[0]["result"]["planId"].is_string(), "{r:?}");
    let r=f.run(&[json!(["v1.resources",{"action":"decide","planId":r[0]["result"]["planId"],"approve":true}])]);
    assert_eq!(r[0]["result"]["status"], "clean", "{r:?}");
    assert!(
        base.join("volumes/keep.txt").exists()
            && !base.join(entry).exists()
            && !base.join("node_modules/.cache/webpack").exists()
    );
}

#[cfg(windows)]
#[test]
fn broken_sleep_data_cannot_unlock_or_publish_partial_environment() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    put(
        &f,
        "node_modules/demo/package.json",
        r#"{"name":"demo","version":"1.0.0"}"#,
    );
    let id = import_root(&f);
    let execute = |op: &str| {
        let plan = f.run(&[json!(["v1.resources",{"action":"preview","operation":op,"id":id}])]);
        assert!(plan[0]["result"]["planId"].is_string(), "{plan:?}");
        f.run(&[json!(["v1.resources",{"action":"decide","planId":plan[0]["result"]["planId"],"approve":true}])])
    };
    assert_eq!(execute("sleep")[0]["result"]["verified"], true);
    let vault = rusqlite::Connection::open(f.0.join("data/snapshots.sqlite")).unwrap();
    vault.execute("UPDATE chunks SET body=x'ffff'", []).unwrap();
    drop(vault);
    assert_eq!(execute("wake")[0]["error"]["code"], -32204);
    assert!(!f.0.join("work/node_modules").exists());
    let r = f.run(&[
        json!(["v1.resources",{"action":"list"}]),
        json!(["v1.import",[{"directory":".","project":"."}]]),
    ]);
    assert_eq!(r[0]["result"]["projects"][0]["sleeping"], true);
    assert_eq!(r[1]["error"]["code"], -32301);
}

#[cfg(windows)]
#[test]
fn sleep_refuses_shared_workspaces_and_internal_recovery_points() {
    let f = Fixture::new();
    put(&f, "package.json", r#"{"workspaces":["apps/*"]}"#);
    put(&f, "node_modules/demo/package.json", "{}");
    put(&f, "requirements.txt", "");
    put(&f, ".venv/pyvenv.cfg", "version = 3.13");
    put(&f, ".venv/Lib/site-packages/demo.py", "pass");
    let id = import_root(&f);
    let sleep = json!(["v1.resources",{"action":"preview","operation":"sleep","id":id}]);
    assert_eq!(
        f.run(std::slice::from_ref(&sleep))[0]["error"]["code"],
        -32300
    );
    put(&f, "package.json", "{}");
    put(
        &f,
        &format!(".venv/Lib/.firem-restore-{}/demo", Uuid::new_v4()),
        "restore",
    );
    assert_eq!(f.run(&[sleep])[0]["error"]["code"], -32300);
}

#[test]
fn ai_offline_node_advice_does_not_create_changes() {
    let f = Fixture::new();
    put(&f, "package.json", r#"{"dependencies":{"demo":"2.0.0"}}"#);
    put(
        &f,
        "node_modules/demo/package.json",
        r#"{"name":"demo","version":"1.0.0"}"#,
    );
    let id = import_root(&f);
    let s = json!({"directory":".","scope":"node_modules"});
    let r = f.run(&[
        json!(["v1.ai",{"id":id,"action":"local","selection":s}]),
        json!(["v1.ai",{"id":id,"action":"preview","selection":s}]),
        json!(["v1.history",{"id":id}]),
    ]);
    assert_eq!(
        r[0]["result"]["fixes"],
        json!([{"name":"demo","version":"2.0.0"}]),
        "{r:?}"
    );
    assert_eq!(r[1]["error"]["code"], -32407);
    assert_eq!(r[2]["result"]["items"], json!([]));
}

#[cfg(windows)]
#[test]
fn ai_source_cannot_cross_component_and_link_boundaries() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    put(&f, "child/package.json", "{}");
    put(&f, "child/main.ts", "const internal = 1;");
    fs::hard_link(f.0.join("work/child/main.ts"), f.0.join("work/ref.ts")).unwrap();
    put(&f, "child/separate.ts", "const internal = 2;");
    let id = import_root(&f);
    let config = json!({"provider":"ollama","model":"test","endpoint":"http://127.0.0.1:11434/api/chat","verified":true,"modelLevel":3,"projectLevel":3,"dailyLimit":1,"maxTokens":512});
    let preview = |path: &str| json!(["v1.ai",{"action":"preview","id":id,"selection":{"directory":".","scope":"node_modules","source":{"path":path,"start":1,"end":1}}}]);
    let r = f.run(&[
        json!(["v1.import",[{"directory":"child","project":"child"}]]),
        json!(["v1.ai",{"id":id,"action":"save","config":config,"revision":""}]),
        preview("child/separate.ts"),
        preview("CHILD/separate.ts"),
        preview("ref.ts"),
    ]);
    assert_eq!(r[1]["result"]["level"], 2, "{r:?}");
    for result in &r[2..] {
        assert_eq!(result["error"]["code"], -32403, "{result:?}")
    }
}

#[test]
fn ai_rejects_insecure_endpoints_and_invalidates_old_config() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    let id = import_root(&f);
    let save = |endpoint: &str| json!(["v1.ai",{"id":id,"action":"save","revision":"","config":{"provider":"compatible","model":"test","endpoint":endpoint,"verified":false,"modelLevel":2,"projectLevel":2,"dailyLimit":10,"maxTokens":512}}]);
    let r = f.run(&[
        save("http://remote.example/v1/chat/completions"),
        save("https://user:password@remote.example/v1/chat/completions"),
        save("https://remote.example/v1/chat/completions?token=oops"),
        save("https://remote.example/v1/chat/completions"),
        save("https://other.example/v1/chat/completions"),
    ]);
    for result in &r[..3] {
        assert_eq!(result["error"]["code"], -32401)
    }
    assert_eq!(r[3]["result"]["level"], 1);
    assert_eq!(r[4]["error"]["code"], -32400);
}

fn mcp_cli(f: &Fixture, root: &str, token: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_firem-service"))
        .current_dir(&f.0)
        .args([root, "data", "mcp-call", "firem_list_projects"])
        .env("FIREM_MCP_TOKEN", token)
        .output()
        .unwrap()
}
fn mcp_grant(f: &Fixture, id: &Value) -> String {
    let r=f.run(&[json!(["v1.mcp",{"action":"issue","projects":[id],"days":1,"label":"editor","dependencies":false,"confirm":true}])]);
    r[0]["result"]["token"].as_str().unwrap().to_string()
}
#[test]
fn mcp_authority_is_bound_to_workspace_expiry_and_mode() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    fs::create_dir(f.0.join("other")).unwrap();
    let id = import_root(&f);
    let token = mcp_grant(&f, &id);
    assert!(mcp_cli(&f, "work", &token).status.success());
    assert!(!mcp_cli(&f, "other", &token).status.success());
    let wrong_mode = Command::new(env!("CARGO_BIN_EXE_firem-service"))
        .current_dir(&f.0)
        .args(["work", "data", "list"])
        .env("FIREM_MCP_TOKEN", &token)
        .output()
        .unwrap();
    assert!(!wrong_mode.status.success() && wrong_mode.stdout.is_empty());
    let db = rusqlite::Connection::open(f.0.join("data/firem.sqlite")).unwrap();
    db.execute("UPDATE mcp_clients SET expires=unixepoch()", [])
        .unwrap();
    let expired = mcp_cli(&f, "work", &token);
    assert!(!expired.status.success() && expired.stdout.is_empty());
    let r = f.run(&[json!(["v1.mcp",{"action":"list"}])]);
    assert_eq!(r[0]["result"]["clients"][0]["state"], "expired");
    assert_eq!(r[0]["result"]["history"][0]["outcome"], "denied");
    assert!(!r[0].to_string().contains(&token));
}
#[test]
fn mcp_grants_are_atomic_and_removed_projects_cannot_transfer_access() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    let id = import_root(&f);
    let r=f.run(&[
        json!(["v1.mcp",{"action":"issue","projects":[id,"absent"],"days":1,"label":"editor","dependencies":true,"confirm":true}]),
        json!(["v1.mcp",{"action":"list"}])
    ]);
    assert!(r[0]["error"].is_object());
    assert_eq!(r[1]["result"]["clients"], json!([]));
    let token = mcp_grant(&f, &id);
    f.run(&[json!(["v1.remove",{"id":id,"confirm":true}])]);
    assert_ne!(id, import_root(&f));
    assert!(!mcp_cli(&f, "work", &token).status.success());
}

#[test]
fn mcp_withholds_data_if_audit_fails() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    let token = mcp_grant(&f, &import_root(&f));
    let db = rusqlite::Connection::open(f.0.join("data/firem.sqlite")).unwrap();
    db.execute_batch("CREATE TRIGGER reject_mcp BEFORE INSERT ON mcp_audit BEGIN SELECT RAISE(ABORT,'audit unavailable'); END;").unwrap();
    let result = mcp_cli(&f, "work", &token);
    assert!(!result.status.success() && result.stdout.is_empty());
}

#[test]
fn automation_validates_rules_and_rejects_outdated_edits() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    let _ = import_root(&f);
    let list = json!(["v1.automation",{"action":"list"}]);
    let r = f.run(std::slice::from_ref(&list));
    let state = &r[0]["result"];
    let settings = &state["settings"];
    assert_eq!(settings["mode"], "manual");
    let save = |s: &Value| json!(["v1.automation",{"action":"save","revision":state["revision"],"settings":s}]);
    for (key, value) in [
        ("action", json!("clean")),
        ("trigger", json!("shell")),
        ("target", json!("..")),
        ("minutes", json!(0)),
        ("script", json!("untrusted")),
    ] {
        let mut bad = settings.clone();
        bad["rules"][0][key] = value;
        assert!(f.run(&[save(&bad)])[0]["error"].is_object());
    }
    let mut edited = settings.clone();
    edited["rules"][0]["enabled"] = json!(false);
    edited["rules"].as_array_mut().unwrap().pop();
    let result = f.run(&[save(&edited), save(settings), list]);
    assert!(result[1]["error"].is_object());
    assert_eq!(result[2]["result"]["settings"], edited);
    assert_eq!(result[2]["result"]["due"].as_object().unwrap().len(), 2);
}

#[cfg(windows)]
#[test]
fn automation_scopes_static_checks_and_only_reminds_for_cache() {
    let f = Fixture::new();
    put(
        &f,
        "one/package.json",
        r#"{"scripts":{"install":"exit 1"}}"#,
    );
    put(&f, "two/requirements.txt", "demo==1.0");
    put(&f, "two/app.py", "pass");
    let cache = "two/__pycache__/app.cpython-312.pyc";
    put(&f, cache, &"x".repeat(1048576));
    let r=f.run(&[
        json!(["v1.import",[{"directory":"one","project":"one"},{"directory":"two","project":"two"}]]),
        json!(["v1.list"]),json!(["v1.automation",{"action":"list"}])
    ]);
    let project = &r[1]["result"]["components"][0]["id"];
    let old = &r[2]["result"];
    let mut settings = old["settings"].clone();
    settings["rules"][0]["target"] = json!("favorites");
    settings["rules"][3]["threshold"] = json!(1);
    let out = f.run(&[
        json!(["v1.update",{"id":project,"favorite":true}]),
        json!(["v1.automation",{"action":"save","settings":settings,"revision":old["revision"]}]),
    ]);
    let run = |i: usize| json!(["v1.automation",{"action":"run","revision":out[1]["result"]["revision"],"ruleId":settings["rules"][i]["id"]}]);
    let out = f.run(&[run(0), run(3)]);
    let jobs = out[1]["result"]["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 2, "{out:?}");
    assert_eq!(jobs[1]["directory"], "one");
    assert_eq!(jobs[0]["state"], "warning");
    assert!(f.0.join("work").join(cache).is_file());
}

#[test]
fn automation_deduplicates_and_cancels_pending_work() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    import_root(&f);
    let old = f.run(&[json!(["v1.automation",{"action":"list"}])]);
    let mut settings = old[0]["result"]["settings"].clone();
    settings["mode"] = json!("service");
    let saved=f.run(&[json!(["v1.automation",{"action":"save","revision":old[0]["result"]["revision"],"settings":settings}])]);
    let run = json!(["v1.automation",{"action":"run","revision":saved[0]["result"]["revision"],"ruleId":settings["rules"][0]["id"]}]);
    let r = f.run(&[run.clone(), run]);
    assert_eq!(r[1]["result"]["pending"], 1);
    let id = &r[1]["result"]["jobs"][0]["id"];
    let cancel = json!(["v1.automation",{"action":"cancel","jobId":id}]);
    let result = f.run(&[cancel.clone(), cancel]);
    assert_eq!(result[0]["result"]["jobs"][0]["state"], "cancelled");
    assert!(result[1]["error"].is_object());
}

#[test]
fn migration_rechecks_local_evidence_and_rolls_back_the_entire_group() {
    let f = Fixture::new();
    f.file("new/api/pyproject.toml");
    f.file("new/web/package.json");
    let id = Uuid::new_v4().to_string();
    let path = f.0.join("portable.json");
    let backup = json!({"format":1,"projects":[{"id":id,"directory":"old","components":["old/api","old/web"],"favorite":true,"tags":["demo"]}]});
    fs::write(&path, backup.to_string()).unwrap();
    let mut args = json!({"op":"preview","path":path,"mapping":{(id.clone()):"new"}});
    let preview = f.run(&[json!(["v1.maintenance", args]), json!(["v1.list"])]);
    assert_eq!(preview[0]["result"]["blocked"], false);
    assert_eq!(preview[1]["result"]["components"], json!([]));
    args["token"] = preview[0]["result"]["token"].clone();
    args["op"] = json!("apply");
    args["confirm"] = json!(true);
    f.file("new/api/package.json");
    let stale = f.run(&[json!(["v1.maintenance", args]), json!(["v1.list"])]);
    assert_eq!(stale[0]["error"]["code"], -32806);
    assert_eq!(stale[1]["result"]["components"], json!([]));
    fs::remove_file(f.0.join("work/new/api/package.json")).unwrap();
    let applied = f.run(&[json!(["v1.maintenance", args]), json!(["v1.list"])]);
    assert_eq!(applied[0]["result"]["applied"], true);
    let rows = applied[1]["result"]["components"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for row in rows {
        assert_eq!(row["project"], "new");
        assert_eq!(row["id"], id);
        assert_eq!(row["tags"], json!(["demo"]));
    }
}

#[test]
fn migration_rejects_partial_and_unrecognized_backups() {
    let f = Fixture::new();
    f.file("api/package.json");
    let path = f.0.join("invalid.json");
    let make = |dir: &str| json!({"id":Uuid::new_v4().to_string(),"directory":dir,"components":[dir],"favorite":false,"tags":[]});
    let mut backup = json!({"format":1,"projects":[make("api"),make("missing")]});
    fs::write(&path, backup.to_string()).unwrap();
    let preview = json!(["v1.maintenance",{"op":"preview","path":path}]);
    let result = f.run(&[preview.clone(), json!(["v1.list"])]);
    assert_eq!(result[0]["result"]["blocked"], true);
    assert_eq!(result[1]["result"]["components"], json!([]));
    backup["credential"] = json!("unexpected");
    fs::write(path, backup.to_string()).unwrap();
    assert_eq!(f.run(&[preview])[0]["error"]["code"], -32801);
}

#[test]
fn library_groups_and_lazy_members_preserve_evidence() {
    let f = Fixture::new();
    for file in [
        "a/package.json",
        "z/.git/HEAD",
        "z/接口/pyproject.toml",
        "z/web/package.json",
    ] {
        f.file(file);
    }
    let rows=f.run(&[
        json!(["v1.import",[{"directory":"a","project":"a"},{"directory":"z/接口","project":"z"},{"directory":"z/web","project":"z"}]]),
        json!(["v1.list"])
    ]);
    let legacy = rows[1]["result"]["components"].as_array().unwrap();
    let id = &legacy[1]["id"];
    let rows = f.run(&[
        json!(["v1.update",{"id":id,"tags":["工具"],"favorite":true}]),
        json!(["v1.library"]),
        json!(["v1.members",{"id":id}]),
        json!(["v1.members", {}]),
        json!(["v1.groups"]),
    ]);
    let cards = &rows[1]["result"]["projects"];
    assert_eq!(cards.as_array().unwrap().len(), 2);
    let p = &cards[0];
    assert_eq!(p["id"], *id);
    assert_eq!(p["count"], 2);
    assert_eq!(p["tags"], json!(["工具"]));
    assert_eq!(p["kinds"].as_array().unwrap().len(), 2);
    for term in ["z/接口", "pyproject.toml", "package.json"] {
        assert!(p["search"].as_str().unwrap().lines().any(|s| s == term));
    }
    assert!(p.get("evidence").is_none());
    assert_eq!(rows[2]["result"]["components"].as_array().unwrap().len(), 2);
    assert_eq!(
        rows[2]["result"]["components"][0]["evidence"],
        legacy[1]["evidence"]
    );
    assert_eq!(rows[3]["error"]["code"], -32602);
    assert_eq!(rows[4]["result"]["groups"].as_array().unwrap().len(), 3);
}

#[test]
fn paged_queries_stay_in_the_selected_environment_and_workspace() {
    let f = Fixture::new();
    put(&f, "requirements.txt", "root-pkg==1\nmissing-pkg==2\n");
    for scope in [".venv", "venv"] {
        put(&f, &format!("{scope}/pyvenv.cfg"), "version = 3.12.0");
        for (name, requires) in [
            ("root-pkg", "middle"),
            ("middle", "leaf"),
            ("leaf", "middle"),
        ] {
            put(
                &f,
                &format!("{scope}/Lib/site-packages/{name}-1.dist-info/METADATA"),
                &format!("Name: {name}\nVersion: 1\nRequires-Dist: {requires}>=1\n"),
            );
        }
    }
    let id = import_root(&f);
    let target = json!({"id":id,"directory":".","scope":".venv"});
    let replies=f.run(&[
        json!(["v1.update",{"id":id,"tags":["测试"],"favorite":true}]),
        json!(["v1.inspect",{"id":id,"summaryOnly":true}]),
        json!(["v1.environmentSummary",{"id":id}]),
        json!(["v1.projectSearch",{"query":"测试 REQUIREMENTS","tag":"测试","kind":"Python","favorite":true,"filter":{"name":"leaf","installed":"1"}}]),
        json!(["v1.projectSearch",{"filter":{"name":"leaf","status":"missing"}}]),
        json!(["v1.dependencySearch",{"filter":{"name":"leaf"},"page":{"limit":1}}]),
        json!(["v1.dependencySearch",{"filter":{"name":"leaf"},"page":{"limit":1,"offset":1}}]),
        json!(["v1.dependencySearch",{"id":id,"query":"MISS","filter":{"scope":"venv","mode":"different"}}]),
        json!(["v1.dependencyPath",{"target":target,"name":"leaf"}]),
        json!(["v1.diagnostics",{"target":target,"page":{"limit":1}}]),
        json!(["v1.dependencies",{"id":id}]),
        json!(["v1.dependencySearch",{}]),
        json!(["v1.dependencySearch",{"id":id,"page":{"limit":201}}]),
        json!(["v1.dependencySearch",{"id":id,"query":"%"}]),
        json!(["v1.projectSearch",{"extra":1}]),
        json!(["v1.dependencyPath",{"target":target,"name":"not-present"}]),
    ]);
    for r in &replies[..11] {
        assert!(r.get("error").is_none(), "{r}")
    }
    for r in &replies[1..3] {
        let env = &r["result"]["environments"][0];
        assert_eq!(env["packageCount"], 4, "{env}");
        assert_eq!(env["differences"], 1);
        assert!(env.get("packages").is_none());
        assert!(env["runtime"].get("diagnostics").is_none());
        assert!(env["runtime"].get("constraints").is_none());
    }
    assert_eq!(replies[3]["result"]["items"][0]["id"], id);
    assert_eq!(replies[4]["result"]["total"], 0);
    assert_eq!(replies[5]["result"]["total"], 2);
    assert_eq!(replies[5]["result"]["nextOffset"], 1);
    assert_ne!(
        replies[5]["result"]["items"][0]["scope"],
        replies[6]["result"]["items"][0]["scope"]
    );
    assert!(replies[6]["result"]["nextOffset"].is_null());
    assert_eq!(replies[7]["result"]["items"][0]["name"], "missing-pkg");
    assert_eq!(
        replies[8]["result"]["path"],
        json!(["root-pkg", "middle", "leaf"])
    );
    assert_eq!(replies[9]["result"]["items"][0]["code"], "missing");
    assert!(replies[10]["result"]["environments"][0]["packages"].is_object());
    for i in [11, 12, 14] {
        assert_eq!(replies[i]["error"]["code"], -32602)
    }
    assert_eq!(replies[13]["result"]["total"], 0);
    assert_eq!(replies[15]["error"]["code"], -32006);
    fs::create_dir(f.0.join("other")).unwrap();
    let other = f.run_at(
        "other",
        &[
            json!(["v1.projectSearch", {}]),
            json!(["v1.dependencySearch",{"filter":{"name":"leaf"}}]),
            json!(["v1.environmentSummary",{"id":id}]),
            json!(["v1.dependencyPath",{"target":target,"name":"leaf"}]),
            json!(["v1.diagnostics",{"target":target}]),
            json!(["v1.dependencySearch",{"id":id}]),
        ],
    );
    for r in &other[..2] {
        assert_eq!(r["result"]["total"], 0)
    }
    for r in &other[2..] {
        assert_eq!(r["error"]["code"], -32004)
    }
}

#[cfg(windows)]
#[test]
fn activity_review_restore_and_resource_expiry() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    let file = "node_modules/demo/package.json";
    put(&f, file, r#"{"name":"demo","version":"1.0.0"}"#);
    put(&f, "requirements.txt", "");
    put(&f, "demo.py", "pass");
    let cache = "__pycache__/demo.cpython-312.pyc";
    put(&f, cache, "cache");
    let id = import_root(&f);
    let api = |args| snapshot(&f, &id, "node_modules", args);
    let source = api(json!({"action":"save","name":"起点"}))["result"]["snapshotId"].clone();
    put(&f, file, r#"{"name":"demo","version":"2.0.0"}"#);
    let plan = api(json!({"action":"preview","snapshotId":source}))["result"].clone();
    let review = json!({"action":"review","planId":plan["planId"]});
    let restored = api(review.clone());
    assert!(plan["planId"].is_string(), "{plan}");
    assert_eq!(restored["result"], plan);
    assert!(fs::read_to_string(f.0.join("work").join(file))
        .unwrap()
        .contains("2.0.0"));
    let result = api(
        json!({"action":"decide","planId":plan["planId"],"approve":true,"includeInspection":true,"summaryOnly":true}),
    );
    assert_eq!(result["result"]["status"], "restored", "{result}");
    assert!(
        result["result"]["inspection"]["environments"][0]["runtime"]["diagnosticCount"].is_number()
    );
    assert!(result["result"]["inspection"]["environments"][0]
        .get("packages")
        .is_none());
    assert!(api(review)["error"].is_object());
    let create = json!(["v1.resources",{"action":"preview","id":id,"operation":"clean","items":[{"directory":".","scope":"__pycache__"}]}]);
    let rows = f.run(&[
        create.clone(),
        json!(["v1.resources",{"action":"list","id":id}]),
    ]);
    let token = &rows[0]["result"]["planId"];
    assert_eq!(rows[1]["result"]["cleanableBytes"], 5, "{rows:?}");
    let review = json!(["v1.resources",{"action":"review","id":id,"planId":token}]);
    let r = f.run(&[
        review.clone(),
        json!(["v1.activity",{"id":id,"page":{"limit":1}}]),
        json!(["v1.activity",{"id":id,"kind":"snapshot","status":"restored"}]),
        json!(["v1.resources",{"action":"review","id":"wrong","planId":token}]),
        json!(["v1.activity",{"kind":"resources","ruleId":"xyz"}]),
    ]);
    assert_eq!(r[0]["result"]["items"], rows[0]["result"]["items"]);
    assert!(r[0]["result"]["expiresAt"].is_number());
    assert_eq!(r[1]["result"]["total"], 2, "{r:?}");
    assert_eq!(r[1]["result"]["nextOffset"], 1);
    assert_eq!(
        r[2]["result"]["items"][0]["checkpoint"],
        result["result"]["checkpoint"]
    );
    assert!(r[3]["error"].is_object() && r[4]["error"].is_object());
    fs::create_dir(f.0.join("other")).unwrap();
    let other = f.run_at(
        "other",
        &[
            review.clone(),
            json!(["v1.activity", {}]),
            json!(["v1.activity",{"id":id}]),
        ],
    );
    assert!(other[0]["error"].is_object());
    assert_eq!(other[1]["result"]["total"], 0);
    assert_eq!(other[2]["error"]["code"], -32004);
    put(&f, cache, "updated");
    assert!(f.run(&[review.clone()])[0]["error"].is_object());
    rusqlite::Connection::open(f.0.join("data/firem.sqlite"))
        .unwrap()
        .execute("UPDATE resource_plans SET created=unixepoch()-901", [])
        .unwrap();
    let past = f.run(&[
        review,
        json!(["v1.resources",{"action":"decide","planId":token,"approve":true}]),
        json!(["v1.activity",{"status":"expired"}]),
    ]);
    assert!(past[0]["error"].is_object() && past[1]["error"].is_object());
    assert_eq!(past[2]["result"]["items"][0]["planId"], *token);
    assert!(f.0.join("work").join(cache).exists());
}

#[test]
fn activity_automation_scope_cancel_and_retry() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    let id = import_root(&f);
    let old = f.run(&[json!(["v1.automation",{"action":"list"}])]);
    let mut settings = old[0]["result"]["settings"].clone();
    settings["mode"] = json!("service");
    settings["rules"][0]["target"] = json!("favorites");
    let rule = &settings["rules"][0]["id"];
    let saved=f.run(&[json!(["v1.update",{"id":id,"favorite":true}]),json!(["v1.automation",{"action":"save","revision":old[0]["result"]["revision"],"settings":settings}])]);
    let rev = &saved[1]["result"]["revision"];
    let list = json!(["v1.activity",{"kind":"automation","id":id,"ruleId":rule}]);
    let jobs = f.run(&[
        json!(["v1.automation",{"action":"run","ruleId":rule,"revision":rev}]),
        list.clone(),
    ]);
    let job = &jobs[1]["result"]["items"][0]["jobId"];
    assert!(job.is_number(), "{jobs:?}");
    let wrong = f.run(&[
        json!(["v1.automation",{"action":"cancel","jobId":job,"id":"wrong"}]),
        list.clone(),
    ]);
    assert!(wrong[0]["error"].is_object());
    assert_eq!(wrong[1]["result"]["items"][0]["status"], "queued");
    let db = rusqlite::Connection::open(f.0.join("data/firem.sqlite")).unwrap();
    db.execute("UPDATE jobs SET state='failed'", []).unwrap();
    let retry =
        json!(["v1.automation",{"action":"retry","jobId":job,"revision":rev,"ruleId":rule}]);
    let r = f.run(&[
        json!(["v1.update",{"id":id,"favorite":false}]),
        retry.clone(),
        json!(["v1.update",{"id":id,"favorite":true}]),
        retry,
        list,
    ]);
    assert!(r[1]["error"].is_object());
    assert_eq!(r[4]["result"]["total"], 2, "{r:?}");
    assert_eq!(r[4]["result"]["items"][0]["trigger"], "retry");
}

#[test]
fn activity_pages_jobs_with_equal_timestamps_without_initializing_worker() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    let id = import_root(&f);
    let db = rusqlite::Connection::open(f.0.join("data/firem.sqlite")).unwrap();
    db.execute(
        "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<125)
        INSERT INTO jobs(workspace,rule,label,project,directory,trigger_kind,state,created)
        SELECT workspace,'daily','check',id,directory,'timer','done',123 FROM projects,seq",
        [],
    )
    .unwrap();
    let page = |offset| json!(["v1.activity",{"id":id,"kind":"automation","ruleId":"daily","status":"done","page":{"offset":offset,"limit":50}}]);
    let result = f.run(&[
        page(0),
        page(50),
        page(100),
        page(125),
        json!(["v1.activity",{"page":{"limit":0}}]),
    ]);
    let mut ids = vec![];
    for r in &result[..4] {
        assert_eq!(r["result"]["total"], 125);
        for item in r["result"]["items"].as_array().unwrap() {
            ids.push(item["jobId"].as_u64().unwrap());
        }
    }
    assert_eq!(ids, (1..=125).rev().collect::<Vec<u64>>());
    assert!(result[2]["result"]["nextOffset"].is_null());
    assert_eq!(result[4]["error"]["code"], -32602);
    assert_eq!(
        db.query_row("SELECT count(*) FROM automation", [], |r| r
            .get::<_, u64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn rc9_status_and_scoped_access_do_not_initialize_or_leak() {
    let f = Fixture::new();
    for d in ["a", "b"] {
        put(&f, &format!("{d}/package.json"), "{}");
    }
    let list = f.run(&[
        json!(["v1.workspaceStatus", {}]),
        json!(["v1.import",[{"project":"a","directory":"a"},{"project":"b","directory":"b"}]]),
        json!(["v1.list", {}]),
    ]);
    assert_eq!(
        list[0]["result"]["maintenance"]["canImportRules"], true,
        "{list:?}"
    );
    let a = &list[2]["result"]["components"][0]["id"];
    let b = &list[2]["result"]["components"][1]["id"];
    let status = json!(["v1.workspaceStatus",{"id":a}]);
    let grants = json!(["v1.accessLog",{"kind":"grants","id":a}]);
    let r=f.run(&[json!(["v1.mcp",{"action":"issue","confirm":true,"projects":[a,b],"label":"two","days":1,"dependencies":true}]),
        status.clone(),grants.clone(),json!(["v1.automation",{"action":"status"}]),json!(["v1.maintenance",{"op":"status"}])]);
    let secret = r[0]["result"]["token"].as_str().unwrap();
    let client = &r[0]["result"]["clients"][0]["id"];
    assert_eq!(r[1]["result"]["mcp"]["diagnostics"], 1);
    assert_eq!(r[1]["result"]["ai"]["level"], 0);
    assert_eq!(r[1]["result"]["background"], r[3]["result"]);
    assert_eq!(r[1]["result"]["maintenance"], r[4]["result"]);
    assert_eq!(r[2]["result"]["items"][0]["clientId"], *client);
    assert_eq!(r[2]["result"]["items"][0]["dependencies"], true);
    assert_eq!(r[3]["result"]["configured"], false);
    assert!(!format!("{:?}", &r[1..]).contains(secret));
    let db = rusqlite::Connection::open(f.0.join("data/firem.sqlite")).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM automation", [], |r| r
            .get::<_, u64>(0))
            .unwrap(),
        0
    );
    let revoke =
        json!(["v1.mcp",{"action":"revokeProject","id":a,"clientId":client,"confirm":true}]);
    fs::create_dir(f.0.join("other")).unwrap();
    let other = f.run_at(
        "other",
        &[
            status.clone(),
            grants.clone(),
            revoke.clone(),
            json!(["v1.accessLog",{"kind":"mcp"}]),
        ],
    );
    assert!(other[..3].iter().all(|v| v.get("error").is_some()));
    assert_eq!(other[3]["result"]["total"], 0);
    let results = f.run(&[
        json!(["v1.mcp",{"action":"revokeProject","id":a,"clientId":client}]),
        revoke.clone(),
        revoke,
        grants,
        json!(["v1.accessLog",{"kind":"grants","id":b}]),
        json!(["v1.accessLog",{"kind":"mcp","id":a,"clientId":client,"page":{"limit":1}}]),
        json!(["v1.accessLog",{"kind":"ai"}]),
    ]);
    assert!(results[0]["error"].is_object() && results[2]["error"].is_object());
    assert_eq!(results[1]["result"]["status"], "revoked");
    assert_eq!(results[3]["result"]["total"], 0);
    assert_eq!(results[4]["result"]["total"], 1);
    assert_eq!(
        results[5]["result"]["items"][0]["operation"],
        "revoke_project"
    );
    assert_eq!(results[5]["result"]["nextOffset"], 1);
    assert_eq!(results[6]["error"]["code"], -32602);
    assert!(!format!("{results:?}").contains(secret));
}

#[test]
fn rc9_backup_inspection_and_stale_heartbeat() {
    let f = Fixture::new();
    put(&f, "package.json", "{}");
    import_root(&f);
    let path = f.0.join("backup.json");
    let inspect = json!(["v1.maintenance",{"op":"inspectBackup","path":path}]);
    let r = f.run(&[
        json!(["v1.automation",{"action":"list"}]),
        json!(["v1.maintenance",{"op":"export","path":path}]),
        inspect.clone(),
    ]);
    assert_eq!(r[2]["result"]["rules"], 5, "{r:?}");
    assert_eq!(r[2]["result"]["components"], 1);
    assert!(r[2]["result"].get("token").is_none());
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    doc["projects"][0]["components"] = json!(["../outside"]);
    fs::write(&path, doc.to_string()).unwrap();
    let db = rusqlite::Connection::open(f.0.join("data/firem.sqlite")).unwrap();
    db.execute("UPDATE automation SET settings=json_set(settings,'$.mode','service'), worker='service',heartbeat=unixepoch()-60,watching=1",[]).unwrap();
    let r = f.run(&[inspect, json!(["v1.automation",{"action":"status"}])]);
    assert_eq!(r[0]["error"]["code"], -32801);
    assert_eq!(r[1]["result"]["state"], "stale");
    assert_eq!(r[1]["result"]["watching"], false);
    assert!(r[1]["result"]["nextDue"].is_number());
}
