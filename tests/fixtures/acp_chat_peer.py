"""Executable ACP peer for actual desktop Connect/Send/Stop/Disconnect."""
import json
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
    reply(init,{"protocolVersion":1})
    new=read()
    assert new["method"]=="session/new"
    assert new["params"]["mcpServers"]==[]
    assert Path(new["params"]["cwd"]).resolve()==path.parent
    assert set(new["params"])=={"cwd","mcpServers"}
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
