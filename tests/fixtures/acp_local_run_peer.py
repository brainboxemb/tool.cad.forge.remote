"""Deterministic local ACP authoring peer; no provider, CAD call or execution."""

import json
import sys
from http.client import HTTPConnection
from pathlib import Path
from urllib.parse import urlparse


def read(method):
    request = json.loads(sys.stdin.readline())
    assert request["method"] == method
    return request


def reply(request, value):
    print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": value}), flush=True)


def main():
    init = read("initialize")
    reply(init, {"protocolVersion": 1, "agentCapabilities": {
        "mcpCapabilities": {"http": True}, "sessionCapabilities": {"systemPrompt": {}}
    }})
    new = read("session/new")
    server, = new["params"]["mcpServers"]
    url = urlparse(server["url"])
    assert url.scheme == "http" and url.hostname == "127.0.0.1" and url.path == "/mcp"
    header, = server["headers"]
    assert header["name"] == "Authorization"
    authorization = header["value"]
    assert authorization.startswith("Bearer ")

    def call(method, params=None, name=None, denied=False):
        headers = {
            "Accept": "application/json, text/event-stream",
            "Content-Type": "application/json",
            "Authorization": authorization,
            "MCP-Protocol-Version": "2026-07-28",
            "Mcp-Method": method,
        }
        if name:
            headers["Mcp-Name"] = name
        payload = {"_meta": {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": {"name": "local-run-fixture", "version": "1"},
            "io.modelcontextprotocol/clientCapabilities": {},
        }, **(params or {})}
        conn = HTTPConnection("127.0.0.1", url.port, timeout=10)
        try:
            conn.request("POST", "/mcp", json.dumps({
                "jsonrpc": "2.0", "id": 1, "method": method, "params": payload
            }), headers)
            response = conn.getresponse()
            assert response.status == 200
            value = json.loads(response.read(2*1024*1024+1))
        finally:
            conn.close()
        if denied:
            assert "error" in value or value.get("result", {}).get("isError") is True
            return
        assert "error" not in value and not value["result"].get("isError", False)
        return value["result"]

    def tool(name, args):
        value = call("tools/call", {"name": name, "arguments": args}, name)
        return json.loads(value["content"][0]["text"])

    tools = {row["name"] for row in call("tools/list")["tools"]}
    assert {"model_create", "model_update", "model_read", "run_list"} <= tools
    assert "model_run" not in tools
    rows = []
    for case, source in (
        ("created", "from cbpf import Box\nmodel = Box(1,2,3)\n"),
        ("updated", "from cbpf import Box\nmodel = Box(2,2,2)\n"),
        ("denied", "from _forge_host import call\ncall('document.open','{}')\n"),
    ):
        model = tool("model_create", {
            "name": f"Agent {case}", "source": source, "request_id": f"fixture-{case}"
        })
        if case == "updated":
            source = "from cbpf import Box\nmodel = Box(4,5,6)\n"
            model = tool("model_update", {
                "model_id": model["model_id"], "revision": model["revision"], "source": source
            })
        assert tool("model_read", {"model_id": model["model_id"]})["source"] == source
        assert tool("run_list", {"model_id": model["model_id"]}) == {"runs": []}
        call("tools/call", {"name": "model_run", "arguments": {"model_id": model["model_id"]}},
             "model_run", denied=True)
        rows.append({"case": case, "model_id": model["model_id"], "revision": model["revision"]})
    Path(__file__).with_suffix(".authored.json").write_text(json.dumps(rows), encoding="utf-8")
    reply(new, {"sessionId": "fixture-local-run"})
    assert sys.stdin.read() == ""


if __name__ == "__main__":
    main()
