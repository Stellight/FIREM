"""Exercise the packaged service against a disposable loopback-only model."""
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import subprocess
import tempfile
import threading

KEY = "mock-FIREM-credential-456"
requests = []


class Receiver(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        requests.append((self.path, self.headers.get("Authorization"), body))
        if self.path.startswith("/redirect"):
            self.send_response(307)
            self.send_header("Location", "/stolen")
            self.end_headers()
            return
        answer = json.dumps({"summary": "Upgrade demo to match requirements", "fixes": [
            {"name": "demo", "version": "2.1"},
            {"name": "unknown", "version": "9.0"},
            {"name": "demo", "version": "1.0"},
        ]})
        if self.path == "/api/chat":
            data = {"message": {"content": answer}, "eval_count": 5, "prompt_eval_count": 7}
        else:
            data = {"choices": [{"message": {"content": answer}}], "usage": {"total_tokens": 25}}
        self.send_response(200)
        self.end_headers()
        self.wfile.write(json.dumps(data).encode())


def test(base, origin):
    service = Path(__file__).resolve().parents[3] / "target/debug/firem-service.exe"
    work, data = base / "work", base / "data"
    data.mkdir()
    pkg = work / ".venv/Lib/site-packages/demo.dist-info"
    pkg.mkdir(parents=True)
    (pkg / "METADATA").write_text("Name: demo\nVersion: 1.0\n")
    (work / ".venv/pyvenv.cfg").write_text("version = 3.12")
    (work / "requirements.txt").write_text("demo>=2,<3\n")
    src = work / "a.py"
    original = "import demo\nprint('only_this_snippet')\napi_key = 'do_not_share'\n"
    src.write_text(original)

    def rpc(method, fail=None, **params):
        msg = {"jsonrpc": "2.0", "method": "v1." + method, "id": 1, "params": params}
        raw = subprocess.check_output([service, work, data], input=json.dumps(msg).encode(), timeout=20)
        assert KEY.encode() not in raw and b"do_not_share" not in raw
        reply = json.loads(raw)
        if fail:
            assert reply.get("error", {}).get("code") == fail, reply
        else:
            assert "result" in reply, reply
            return reply["result"]

    rpc("import", components=[{"directory": ".", "project": "."}])
    project = rpc("list")["components"][0]["id"]

    def ai(action, **kw):
        return rpc("ai", action=action, id=project, **kw)

    selection = {"directory": ".", "scope": ".venv"}
    source = dict(selection, source={"path": "a.py", "start": 2, "end": 2})
    assert ai("local", selection=selection)["issues"][0]["name"] == "demo"
    ai("preview", selection=selection, fail=-32407)
    config = dict(ai("get")["config"], provider="compatible", projectLevel=2, modelLevel=2,
                  endpoint=origin + "/v1/chat/completions", model="sandbox")

    def save(**kw):
        return ai("save", revision=ai("get")["revision"], config=config, **kw)

    save(key=KEY)
    ai("preview", selection=source, fail=-32407)
    metadata = ai("preview", selection=selection)
    assert "only_this_snippet" not in json.dumps(metadata) and str(work) not in json.dumps(metadata)
    ai("decide", planId=metadata["planId"], approve=False)
    ai("decide", planId=metadata["planId"], approve=True, selection=selection, fail=-32400)
    config["verified"] = True
    assert save()["hasKey"]
    ai("preview", selection=dict(selection, source={"path": "../a.py", "start": 1, "end": 1}), fail=-32403)
    ai("preview", selection=dict(selection, source={"path": "a.py", "start": 3, "end": 3}), fail=-32404)
    plan = ai("preview", selection=source)
    assert ai("review", planId=plan["planId"], selection=source) == plan
    audit = rpc("accessLog", kind="ai", id=project, status="pending")
    assert audit["total"] == 1 and audit["items"][0]["source"] is True
    assert "only_this_snippet" not in json.dumps(audit) and "digest" not in json.dumps(audit)
    assert rpc("workspaceStatus", id=project)["ai"]["pending"] == 1
    assert not requests
    params = dict(planId=plan["planId"], approve=True, selection=source)
    ai("decide", **params, fail=-32407)
    src.write_text(original.replace("only_this_snippet", "changed"))
    ai("review", planId=plan["planId"], selection=source, fail=-32400)
    ai("decide", **params, approveSource=True, fail=-32400)
    src.write_text(original)
    plan = ai("preview", selection=source)
    config["endpoint"] = origin + "/redirect/chat/completions"
    assert not save()["hasKey"]
    ai("decide", planId=plan["planId"], selection=source, approve=True, approveSource=True, fail=-32400)
    assert not requests
    plan = ai("preview", selection=selection)
    ai("decide", planId=plan["planId"], selection=selection, approve=True, fail=-32405)
    assert len(requests) == 1 and requests[0][1] is None
    config.update(endpoint=origin + "/v1/chat/completions", dailyLimit=2)
    save(key=KEY)
    plan = ai("preview", selection=source)
    result = ai("decide", planId=plan["planId"], selection=source, approve=True, approveSource=True)
    assert requests[-1] == ("/v1/chat/completions", "Bearer " + KEY, plan["body"])
    assert result["tokens"] == 25 and result["fixes"] == [{"name": "demo", "version": "2.1"}], result
    assert "only_this_snippet" in json.dumps(requests) and "do_not_share" not in json.dumps(requests)
    ai("preview", selection=selection, fail=-32408)
    assert len(requests) == 2
    config.update(provider="ollama", endpoint=origin + "/api/chat", dailyLimit=3)
    save()
    plan = ai("preview", selection=selection)
    answer = ai("decide", planId=plan["planId"], selection=selection, approve=True)
    assert answer["tokens"] == 12 and requests[-1][1] is None
    assert ai("get")["used"] == 3
    assert not rpc("history", id=project)["items"]
    assert (pkg / "METADATA").read_text().endswith("1.0\n")
    for file in data.glob("firem.sqlite*"):
        raw = file.read_bytes()
        assert all(s not in raw for s in [KEY.encode(), b"only_this_snippet", b"do_not_share", b"Upgrade demo"])
    print("AI privacy, review, routing, redirection, limits, suggestions and audit passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder, ThreadingHTTPServer(("127.0.0.1", 0), Receiver) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            test(Path(folder), f"http://127.0.0.1:{server.server_port}")
        finally:
            server.shutdown()
