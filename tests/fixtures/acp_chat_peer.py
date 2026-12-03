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
    def call(method,params=None,name=None):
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
            assert "error" not in value and not value["result"].get("isError",False)
            return value["result"]
        finally:
            conn.close()
    def tool(name,arguments=None):
        return json.loads(call("tools/call",{"name":name,"arguments":arguments or {}},name)["content"][0]["text"])
    assert {t["name"] for t in call("tools/list")["tools"]}=={"app_info","connection_status","editor_tabs","editor_read"}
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
    assert Path.cwd()==path.parent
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
    reply(init,{"protocolVersion":1,"agentCapabilities":{"mcpCapabilities":{"http":True}}})
    new=read()
    assert new["method"]=="session/new"
    assert Path(new["params"]["cwd"]).resolve()==path.parent
    assert set(new["params"])=={"cwd","mcpServers"}
    servers=new["params"]["mcpServers"]
    if servers:
        assert len(servers)==1
        qualify_mcp(servers[0],path)
        reply(new,{"sessionId":"fixture","configOptions":options("fast")})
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
