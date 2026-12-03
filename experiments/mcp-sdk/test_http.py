"""Independent HTTP client exercises the test-only SDK server, not the GUI."""
import http.client
import json
from pathlib import Path
import secrets
import select
import subprocess
import sys

META = {"io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": {"name": "independent-probe", "version": "1"},
        "io.modelcontextprotocol/clientCapabilities": {}}


def run(executable: Path, evidence: Path) -> None:
    seed = secrets.token_bytes(32)
    result = {"result": "failed", "cases": []}
    process = subprocess.Popen([str(executable)], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    try:
        process.stdin.write(seed)
        process.stdin.close()
        if not select.select([process.stdout], [], [], 10)[0]:
            raise RuntimeError("Probe did not publish its local port")
        line = process.stdout.readline().decode("ascii").strip()
        if not line.startswith("port="):
            raise RuntimeError("Probe did not start")
        port = int(line.removeprefix("port="))
        credential = "Bearer " + seed.hex()

        def request(name, body, *, extra=None, auth=credential, status=200):
            headers = {"Content-Type": "application/json",
                       "Accept": "application/json, text/event-stream"}
            if auth is not None:
                headers["Authorization"] = auth
            headers.update(extra or {})
            connection = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
            try:
                payload = body if isinstance(body, bytes) else json.dumps(body).encode()
                connection.request("POST", "/mcp", body=payload, headers=headers)
                response = connection.getresponse()
                raw = response.read(1024 * 1024 + 1)
                result["cases"].append({"name": name, "status": response.status})
                assert response.status == status, (name, response.status, raw[:400])
                assert len(raw) <= 1024 * 1024
                return json.loads(raw) if raw and response.getheader("content-type", "").startswith("application/json") else None
            finally:
                connection.close()

        def rpc(method, params, id=1):
            return {"jsonrpc": "2.0", "id": id, "method": method, "params": params}

        legacy = rpc("initialize", {"protocolVersion": "2025-11-25",
            "capabilities": {}, "clientInfo": {"name": "legacy-probe", "version": "1"}})
        assert request("legacy-initialize", legacy)["result"]["protocolVersion"] == "2025-11-25"
        legacy_headers = {"MCP-Protocol-Version": "2025-11-25"}
        request("legacy-initialized", {"jsonrpc":"2.0","method":"notifications/initialized"},
                extra=legacy_headers, status=202)
        assert [x["name"] for x in request("legacy-list", rpc("tools/list", {}), extra=legacy_headers)["result"]["tools"]] == ["probe_info"]
        assert request("legacy-call", rpc("tools/call", {"name":"probe_info","arguments":{}}),
                       extra=legacy_headers)["result"]["content"][0]["text"] == "fixed-read-only-probe"

        def modern(name, method, params, tool=None, status=200):
            headers = {"MCP-Protocol-Version":"2026-07-28", "Mcp-Method":method}
            if tool: headers["Mcp-Name"] = tool
            return request(name, rpc(method, {"_meta":META, **params}), extra=headers, status=status)

        discovery = modern("modern-discover","server/discover",{})
        assert "result" in discovery
        assert [x["name"] for x in modern("modern-list","tools/list",{})["result"]["tools"]] == ["probe_info"]
        assert modern("modern-call","tools/call",{"name":"probe_info","arguments":{}},"probe_info")["result"]["content"][0]["text"] == "fixed-read-only-probe"
        denied = modern("unknown-tool","tools/call",{"name":"run_model","arguments":{}},"run_model")
        assert "error" in denied or denied.get("result",{}).get("isError") is True
        request("missing-auth",legacy,auth=None,status=401)
        request("wrong-auth",legacy,auth="Bearer "+"00"*32,status=401)
        request("origin",legacy,extra={"Origin":"http://127.0.0.1"},status=403)
        request("host-rebinding",legacy,extra={"Host":"example.test"},status=403)
        request("forwarded",legacy,extra={"Forwarded":"for=127.0.0.1"},status=400)
        request("oversize",b"x"*65537,status=413)
        request("malformed",b"{",status=400)
        result["result"] = "passed"
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
        evidence.write_text(json.dumps(result, indent=2), encoding="utf-8")


if __name__ == "__main__":
    run(Path(sys.argv[1]), Path(sys.argv[2]))
