"""Executable ACP peer for actual desktop Connect/Send/Stop/Disconnect."""
import json
from http.client import HTTPConnection
from urllib.parse import urlparse
import os
from pathlib import Path
import subprocess
import sys
import time


def read():
    line=sys.stdin.readline()
    assert line, "client closed early"
    return json.loads(line)


def send(message):
    print(json.dumps(message,separators=(",",":")),flush=True)


def reply(request,result):
    send({"jsonrpc":"2.0","id":request["id"],"result":result})


def update(kind,**fields):
    send({"jsonrpc":"2.0","method":"session/update","params":{
        "sessionId":"fixture","update":{"sessionUpdate":kind,**fields}}})


def options(current):
    return [{"type":"select","id":"model","name":"Model","category":"model",
             "currentValue":current,"options":[{"value":"fast","name":"Fast"},
                                               {"value":"smart","name":"Smart"}]}]


def qualify_mcp(server,path):
    assert set(server)=={"type","name","url","headers"}
    assert server["type"]=="http" and server["name"]=="forge_remote"
    url=urlparse(server["url"])
    assert url.scheme=="http" and url.hostname=="127.0.0.1" and url.path=="/mcp"
    assert len(server["headers"])==1 and server["headers"][0]["name"]=="Authorization"
    auth=server["headers"][0]["value"]
    assert auth.startswith("Bearer ") and len(auth)==71
    meta={"io.modelcontextprotocol/protocolVersion":"2026-07-28",
          "io.modelcontextprotocol/clientInfo":{"name":"assistant-fixture","version":"1"},
          "io.modelcontextprotocol/clientCapabilities":{}}
    def call(method,params=None,name=None,*,denied=False):
        headers={"Accept":"application/json, text/event-stream","Content-Type":"application/json",
                 "Authorization":auth,"MCP-Protocol-Version":"2026-07-28","Mcp-Method":method}
        if name:
            headers["Mcp-Name"]=name
        conn=HTTPConnection("127.0.0.1",url.port,timeout=10)
        try:
            conn.request("POST","/mcp",json.dumps({"jsonrpc":"2.0","id":1,"method":method,
                "params":{"_meta":meta,**(params or {})}}),headers)
            response=conn.getresponse()
            assert response.status==200
            value=json.loads(response.read(2*1024*1024+1))
            if denied:
                assert "error" in value or value.get("result",{}).get("isError",False)
                return None
            assert "error" not in value and not value["result"].get("isError",False)
            return value["result"]
        finally:
            conn.close()
    def tool(name,arguments=None):
        return json.loads(call("tools/call",{"name":name,"arguments":arguments or {}},name)["content"][0]["text"])

    tools={t["name"] for t in call("tools/list")["tools"]}
    if tools=={"model_list","model_create","model_read","model_update","model_validate","run_list","run_read","run_parameters","run_measure","api_index","api_lookup"}:
        index=tool("api_index",{"category":"index"})
        expected=json.loads((path.parent/"reference-expected.json").read_text(encoding="utf-8"))
        assert index["status"]=="matched" and index["forge"]==expected["forge"], (index["forge"],expected["forge"])
        assert index["operation_count"]==expected["operation_count"]
        assert index["categories"]==expected["categories"] and index["geometry_types"]==expected["geometry_types"]
        category=tool("api_index",{"category":"primitives3d"})
        assert any(row["id"]=="primitives3d.box" for row in category["operations"])
        box=tool("api_lookup",{"name":"forge.Box"})
        assert box["operation"]["syntax"]=="Box(length, width, height, *, anchor=Anchor.CENTER, name=None)"
        cut=tool("api_lookup",{"name":"booleans.cut"})
        assert cut["operation"]["syntax"]=="a - b" and cut["operation"]["operators"]==["-"]
        hole=tool("api_lookup",{"name":"Hole.on"})
        assert hole["operation"]["id"]=="primitives3d.hole-on"
        pattern=tool("api_lookup",{"name":"Shape.rectangular_pattern"})
        assert any("consumer_plate" in row["file"] and "rectangular_pattern" in row["code"] for row in pattern["operation"]["examples"])
        assert all("expected" not in row for row in pattern["operation"]["examples"])
        tube=tool("api_lookup",{"name":"forge.Tube"})
        assert tube["operation"]["id"]=="primitives3d.tube"
        assert tube["operation"]["syntax"]=="Tube(*, d, wall, h, axis=Axis.Z, anchor=Anchor.CENTER)"
        contour=tool("api_lookup",{"name":"Contour2D.copy"})
        assert contour["operation"]["id"]=="shape2d.copy"
        shell=tool("api_lookup",{"name":"Shape.shell"})
        assert shell["operation"]["id"]=="features.shell"
        ambiguous=tool("api_lookup",{"name":"move"})
        assert ambiguous["status"]=="ambiguous"
        assert sorted(row["id"] for row in ambiguous["candidates"])==expected["move_candidates"]
        for operation in expected["extra_operations"]:
            observed=tool("api_lookup",{"name":operation["id"]})
            assert observed["operation"]["id"]==operation["id"] and observed["operation"]["syntax"]==operation["syntax"]
        if "AxisLine" in expected["geometry_types"]:
            assert tool("api_lookup",{"name":"forge.AxisLine"})["geometry_type"]["name"]=="AxisLine"
        for invalid in ("forge.box","Shape.cut","../private"):
            call("tools/call",{"name":"api_lookup","arguments":{"name":invalid}},"api_lookup",denied=True)
        models=tool("model_list")["models"]
        assert len(models)==1
        shared=tool("model_read",{"model_id":models[0]["model_id"]})
        native_marker=path.with_suffix(".native_runs")
        if native_marker.exists():
            expected=json.loads(native_marker.read_text(encoding="utf-8"))
            model_id=shared["model_id"]
            runs=tool("run_list",{"model_id":model_id})["runs"]
            assert {r["run_id"] for r in runs}==set(expected["runs"]),runs
            for run_id in expected["runs"]:
                args={"model_id":model_id,"run_id":run_id}
                history=tool("run_read",args)
                assert history["state"]=="succeeded" and history["model_revision"]==shared["revision"]
                measured=tool("run_measure",args)
                assert measured["state"]=="available" and measured["model_revision"]==history["model_revision"]
                assert measured["measurement"]["body_count"]==1
                body=measured["measurement"]["bodies"][0]
                assert body["closed"] is True and abs(body["volume_mm3"]-expected["volume_mm3"])<.001
                assert body["bbox"]==expected["bbox"]
                params=tool("run_parameters",args)
                assert params["state"]=="available" and params["model_revision"]==history["model_revision"]
                assert any(p["name"]=="width_mm" and p["unit"]=="mm" and p["value"]==60 for p in params["parameters"])
            for name in ("run_read","run_parameters","run_measure"):
                for denied_id in ("run-1","run-3"):
                    call("tools/call",{"name":name,"arguments":{"model_id":model_id,"run_id":denied_id}},name,denied=True)
            path.with_suffix(".native_runs_done").write_text(json.dumps({"verified":True,"runs":expected["runs"]}),encoding="utf-8")
            return None
        assert shared["source"].startswith("# shared café") and "path" not in shared and "tab_id" not in shared
        initial={"name":"Agent fixture","source":"# agent-created fixture\nfrom forge import Box\nmodel = Box(1,2,3)\n","request_id":"fixture-create"}
        created=tool("model_create",initial)
        assert tool("model_create",initial)==created
        assert created["model_id"]!=shared["model_id"]
        assert len(tool("model_list")["models"])==2
        assert tool("run_list",{"model_id":created["model_id"]})=={"runs":[]}
        call("tools/call",{"name":"model_read","arguments":{"model_id":"model-1"}},"model_read",denied=True)
        call("tools/call",{"name":"run_parameters","arguments":{"model_id":created["model_id"],"run_id":"run-1"}},"run_parameters",denied=True)
        call("tools/call",{"name":"run_measure","arguments":{"model_id":created["model_id"],"run_id":"run-1"}},"run_measure",denied=True)
        path.with_suffix(".models").write_text(json.dumps({"port":url.port,"model_id":created["model_id"],"revision":created["revision"]}),encoding="utf-8")
        def continue_model():
            # The GUI has now selected a different, ungranted model. The same grant survives.
            assert tool("model_read",{"model_id":shared["model_id"]})==shared
            original_revision=created["revision"]
            if path.with_suffix(".validation_enabled").exists():
                def validate(revision):
                    deadline=time.monotonic()+120
                    while True:
                        observed=tool("model_validate",{"model_id":created["model_id"],"revision":revision})
                        assert observed["revision"]==revision and observed["cad_executed"] is False
                        if observed["status"] not in ("pending","checking"):
                            return observed
                        assert time.monotonic()<deadline, observed
                        time.sleep(.15)
                bad=tool("model_update",{"model_id":created["model_id"],"revision":original_revision,
                    "source":"from forge import MissingSymbol\n"})
                invalid=validate(bad["revision"])
                assert invalid["status"]=="invalid" and invalid["stage"]=="model",invalid
                assert invalid["diagnostics"][0]["code"]=="API_SYMBOL_UNAVAILABLE",invalid
                call("tools/call",{"name":"model_validate","arguments":{"model_id":created["model_id"],"revision":original_revision}},"model_validate",denied=True)
                original_revision=bad["revision"]
            args={"model_id":created["model_id"],"revision":original_revision,"source":"# agent-updated fixture\nfrom forge import Box\nmodel = Box(4,5,6)\n"}
            updated=tool("model_update",args)
            assert updated["revision"]>created["revision"]
            call("tools/call",{"name":"model_update","arguments":args},"model_update",denied=True)
            assert tool("model_read",{"model_id":created["model_id"]})["source"]==args["source"]
            assert len(tool("model_list")["models"])==2
            assert tool("run_list",{"model_id":created["model_id"]})=={"runs":[]}
            call("tools/call",{"name":"model_run","arguments":{"model_id":created["model_id"]}},"model_run",denied=True)
            if path.with_suffix(".validation_enabled").exists():
                valid=validate(updated["revision"])
                assert valid["status"]=="valid" and valid["stage"]=="model",valid
                assert valid["diagnostics"]==[]
                path.with_suffix(".validation_done").write_text(json.dumps(valid),encoding="utf-8")
            path.with_suffix(".models_done").write_text(json.dumps({"model_id":created["model_id"],"revision":updated["revision"]}),encoding="utf-8")
        return continue_model
    assert tools=={"app_info","connection_status","editor_tabs","editor_read"}
    tabs=tool("editor_tabs")
    assert len(tabs["tabs"])==1
    row=tabs["tabs"][0]
    assert tabs["active"]==row["id"]
    observed=tool("editor_read",{"tab_id":row["id"],"revision":row["revision"]})
    assert observed["source"]=="# shared café\nfrom forge import Box\n# region Model\nmodel = Box(20,10,5)\n# endregion\n"
    # No credential or source in the evidence marker.
    path.with_suffix(".mcp").write_text(json.dumps({"port":url.port,"verified":True}),encoding="utf-8")


def main():
    path=Path(__file__).resolve()
    marker=path.with_suffix(".expected_cwd")
    expected=Path(marker.read_text(encoding="utf-8")).resolve() if marker.exists() else path.parent
    assert Path.cwd().resolve()==expected
    assert all(name not in os.environ for name in (
        "FORGE_REMOTE_CONTROL_TOKEN","FORGE_REMOTE_CONTROL_PORT","FORGE_REMOTE_MCP_TOKEN"))
    helper=subprocess.Popen([sys.executable,"-c",
        "import signal,time; signal.signal(signal.SIGTERM,signal.SIG_IGN); time.sleep(120)"],
        **({"creationflags":subprocess.CREATE_NO_WINDOW,"stdin":sys.stdin,"stdout":sys.stdout,"stderr":sys.stderr} if os.name=="nt" else {}))
    path.with_suffix(".launched").write_text(json.dumps({"pid":os.getpid(),"helper":helper.pid}),encoding="utf-8")
    init=read()
    assert init["method"]=="initialize"
    assert init["params"]["clientCapabilities"]["fs"]=={"readTextFile":False,"writeTextFile":False}
    assert init["params"]["clientCapabilities"]["terminal"] is False
    reply(init,{"protocolVersion":1,"agentCapabilities":{"mcpCapabilities":{"http":True},"sessionCapabilities":{"systemPrompt":{}}}})
    new=read()
    assert new["method"]=="session/new"
    assert Path(new["params"]["cwd"]).resolve()==expected
    servers=new["params"]["mcpServers"]
    assert set(new["params"])==({"cwd","mcpServers","systemPrompt"} if servers else {"cwd","mcpServers"})
    if servers:
        assert len(servers)==1
        note=new["params"]["systemPrompt"]
        assert note["mode"]=="append"
        assert "Forge CAD Remote" in note["content"][0]["text"]
        assert "filesystem" in note["content"][0]["text"]
        assert servers[0]["headers"][0]["value"] not in json.dumps(note)
        continuation=qualify_mcp(servers[0],path)
        reply(new,{"sessionId":"fixture","configOptions":options("fast")})
        if continuation:
            prompt=read()
            assert prompt["method"]=="session/prompt"
            assert prompt["params"]["prompt"]==[{"type":"text","text":"update fixture"}]
            continuation()
            update("agent_message_chunk",content={"type":"text","text":"Model updated"})
            reply(prompt,{"stopReason":"end_turn"})
        assert sys.stdin.read()==""
        return
    reply(new,{"sessionId":"fixture","configOptions":options("fast")})
    config=read()
    assert config["method"]=="session/set_config_option"
    assert config["params"]=={"sessionId":"fixture","configId":"model","value":"smart"}
    reply(config,{"configOptions":options("smart")})
    first=read()
    assert first["method"]=="session/prompt"
    assert first["params"]=={"sessionId":"fixture","prompt":[{"type":"text","text":"first turn"}]}
    update("agent_message_chunk",content={"type":"text","text":"First response"})
    update("tool_call",toolCallId="streamed-tool",title="Inspect model",status="in_progress")
    for _ in range(300):
        update("tool_call_update",toolCallId="streamed-tool",content=[])
    update("tool_call_update",toolCallId="streamed-tool",status="completed")
    time.sleep(2.0)
    reply(first,{"stopReason":"end_turn"})
    second=read()
    assert second["method"]=="session/prompt"
    assert second["params"]=={"sessionId":"fixture","prompt":[{"type":"text","text":"second turn"}]}
    update("agent_message_chunk",content={"type":"text","text":"Second response"})
    send({"jsonrpc":"2.0","id":"permission","method":"session/request_permission","params":{
        "sessionId":"fixture","toolCall":{"title":"Pretend operation"},
        "options":[{"optionId":"allow","name":"Allow","kind":"allow_once"}]}})
    permission=read()
    assert permission["id"]=="permission" and permission["result"]["outcome"]["outcome"]=="cancelled"
    cancel=read()
    assert cancel["method"]=="session/cancel" and cancel["params"]=={"sessionId":"fixture"}
    update("agent_message_chunk",content={"type":"text","text":"late"})
    reply(second,{"stopReason":"cancelled"})
    path.with_suffix(".complete").write_text("two turns, config and cancel",encoding="utf-8")
    assert sys.stdin.read()==""


if __name__=="__main__":
    main()
