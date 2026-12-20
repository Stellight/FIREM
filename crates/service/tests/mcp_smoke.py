"""Disposable stdio integration test. Add --sdk with the Python MCP SDK installed."""
import asyncio
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile


async def sdk_test(config):
    from mcp import ClientSession, StdioServerParameters
    from mcp.client.stdio import stdio_client

    server = StdioServerParameters(command=config["command"], args=config["args"],
                                  env={"FIREM_MCP_TOKEN": config["token"]})
    async with stdio_client(server) as (reader, writer):
        async with ClientSession(reader, writer) as session:
            await session.initialize()
            tools = await session.list_tools()
            assert len(tools.tools) == 5
            result = await session.call_tool("firem_list_projects", {})
            assert not result.isError and len(result.structuredContent["items"]) == 1
            print("Python MCP SDK handshake, list and call passed")


def test(base):
    service = Path(__file__).resolve().parents[3] / "target/debug/firem-service.exe"
    root, data = base / "临时 work", base / "dev.firem.desktop"
    data.mkdir()
    for folder in ["public", "private"]:
        path = root / folder
        path.mkdir(parents=True)
        (path / "package.json").write_text('{"dependencies":{"demo":"2.0.0","unrelated":"1.0.0"}}')
        (path / "index.ts").write_text("let password='NO_SOURCE_IN_MCP'")
    pkg = root / "public/node_modules/demo/package.json"
    pkg.parent.mkdir(parents=True)
    pkg.write_text('{"name":"demo","version":"1.0.0"}')

    def rpc(method, **params):
        req = {"jsonrpc": "2.0", "id": 1, "method": "v1." + method, "params": params}
        raw = subprocess.check_output([service, root, data], input=json.dumps(req).encode(), timeout=15)
        answer = json.loads(raw)
        assert "result" in answer, answer
        return answer["result"]

    rpc("import", components=[{"directory": d, "project": d} for d in ("public", "private")])
    projects = {p["project"]: p["id"] for p in rpc("list")["components"]}
    project = projects["public"]

    def issue(deps):
        return rpc("mcp", action="issue", projects=[project], label="test", confirm=True,
                   dependencies=deps, days=1)

    basic = issue(False)
    full = issue(True)
    if "--sdk" in sys.argv:
        asyncio.run(sdk_test(full))

    init = {"protocolVersion": "2025-11-25", "capabilities": {},
            "clientInfo": {"name": "untrusted_123", "version": "1.0"}}
    for config in [None, basic, full]:
        env = {**os.environ, "FIREM_MCP_TOKEN": config["token"] if config else "invalid"}
        with subprocess.Popen([service, root, data, "mcp"], stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, env=env) as process:
            def req(method, params, notify=False):
                message = {"jsonrpc": "2.0", "method": method, "params": params}
                if not notify:
                    message["id"] = "example"
                process.stdin.write(json.dumps(message).encode() + b"\n")
                process.stdin.flush()
                if not notify:
                    line = process.stdout.readline()
                    assert all(s not in line for s in (b"NO_SOURCE_IN_MCP", b"private", b"firem.sqlite",
                                                       b"untrusted_123", b"node.exe", b"untrusted_param"))
                    response = json.loads(line)
                    assert response["id"] == "example", response
                    return response

            def tool(name, **kw):
                return req("tools/call", {"name": "firem_" + name, "arguments": kw})

            try:
                process.stdin.write(b"?" * 70000 + b"\n")
                process.stdin.flush()
                assert json.loads(process.stdout.readline())["error"]["code"] == -32600
                assert "error" in req("tools/list", {})
                start = req("initialize", init)
                if not config:
                    assert start["error"]["code"] == -32501
                    continue
                assert start["result"]["protocolVersion"] == init["protocolVersion"]
                req("notifications/initialized", {}, True)
                assert req("ping", {})["result"] == {}
                tools = req("tools/list", {})["result"]["tools"]
                assert len(tools) == (3 if config is basic else 5)
                assert all(t["annotations"]["readOnlyHint"] for t in tools)
                assert "error" in req("v1.remove", {"id": project, "confirm": True})
                assert "error" in req("v1.mcp", {"action": "issue"})
                assert "error" in tool("untrusted_param")
                assert "error" in tool("list_projects", limit=0)
                assert "error" in tool("get_project", projectId=projects["private"])
                assert "error" in tool("list_environments", projectId=project, refresh=True)
                items = tool("list_projects")["result"]["structuredContent"]["items"]
                assert [p["id"] for p in items] == [project]
                components = tool("get_project", projectId=project)["result"]["structuredContent"]
                assert components["items"][0]["kinds"] == ["JS/TS"]
                if config is basic:
                    assert "error" in tool("diagnose_dependencies", projectId=project, environmentId="any")
                    assert tool("list_environments", projectId=project)["result"]["structuredContent"]["items"] == []
                    rpc("inspect", id=project)
                    pkg.write_text('{"name":"demo","version":"2.0.0"}')
                    continue
                result = tool("list_environments", projectId=project)["result"]["structuredContent"]
                args = {"projectId": project, "environmentId": result["items"][0]["id"]}
                packages = tool("list_dependencies", **args, limit=1)["result"]["structuredContent"]
                assert packages["nextOffset"] == 1 and packages["items"][0]["installed"] == "1.0.0"
                report = tool("diagnose_dependencies", **args)["result"]["structuredContent"]
                assert report["cached"] and report["fixes"][0]["version"] == "2.0.0", report
                assert report["checkedAt"] == result["checkedAt"]
                cli = subprocess.check_output([service, root, data, "mcp-call", "firem_diagnose_dependencies"],
                                              input=json.dumps(args).encode(), env=env, timeout=15)
                assert json.loads(cli) == report
                if "--extension" in sys.argv:
                    (data / "workspace.txt").write_text(str(root), encoding="utf8")
                    script = Path(__file__).resolve().parents[3] / "vscode/smoke.js"
                    subprocess.run(["node", script], env={**env, "LOCALAPPDATA": str(base)}, check=True, timeout=25)
                rpc("mcp", action="revoke", clientId=full["clients"][0]["id"], confirm=True)
                assert tool("list_projects")["error"]["code"] == -32501
            finally:
                process.stdin.close()
                process.wait(timeout=10)
    shared = rpc("mcp", action="issue", projects=list(projects.values()), label="scoped",
                 confirm=True, dependencies=False, days=1)
    client = shared["clients"][0]["id"]
    rpc("mcp", action="revokeProject", id=project, clientId=client, confirm=True)
    env = {**os.environ, "FIREM_MCP_TOKEN": shared["token"]}
    visible = subprocess.check_output([service, root, data, "mcp-call", "firem_list_projects"],
                                      input=b"{}", env=env, timeout=15)
    assert [p["id"] for p in json.loads(visible)["items"]] == [projects["private"]]
    log = rpc("accessLog", kind="mcp", id=project, clientId=client)
    assert log["items"][0]["operation"] == "revoke_project" and shared["token"] not in str(log)
    status = rpc("mcp", action="list")
    assert not status["token"] and len(rpc("list")["components"]) == 2
    assert any(e["outcome"] == "denied" for e in status["history"])
    db = sqlite3.connect(data / "firem.sqlite")
    audit = str(db.execute("select * from mcp_audit").fetchall())
    db.close()
    assert all(s not in audit for s in ("untrusted_param", "NO_SOURCE_IN_MCP", "untrusted_123", "demo"))
    assert full["token"].encode() not in (data / "firem.sqlite").read_bytes()
    print("MCP stdio, CLI, scopes, cache isolation, revocation and audit passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        test(Path(directory).resolve())
