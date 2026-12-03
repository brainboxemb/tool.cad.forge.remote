"""Deterministic ACP peer, inspired by SolidCraft's acp_test_agent example.

No AI, external subprocess, file access or CAD. The client must handle notifications
before the final prompt response and cancel permissions locally.
"""
import json
import sys
import time


def read():
    line = sys.stdin.readline()
    assert line, "client closed early"
    return json.loads(line)


def send(message):
    print(json.dumps(message, separators=(",", ":")), flush=True)


def reply(request, result):
    send({"jsonrpc": "2.0", "id": request["id"], "result": result})


def update(kind, **fields):
    send({"jsonrpc": "2.0", "method": "session/update", "params": {
        "sessionId": "fixture", "update": {"sessionUpdate": kind, **fields}
    }})


def main():
    scenario = sys.argv[1]
    init = read()
    assert init["method"] == "initialize"
    assert init["params"]["clientCapabilities"]["fs"]["writeTextFile"] is False
    assert init["params"]["clientCapabilities"]["terminal"] is False
    if scenario == "duplicate":
        print('{"jsonrpc":"2.0","id":1,"id":1,"result":{"protocolVersion":1}}', flush=True)
        return
    if scenario == "wrong-id":
        send({"jsonrpc": "2.0", "id": init["id"] + 1, "result": {"protocolVersion": 1}})
        return
    if scenario == "malformed":
        print("{not-json}", flush=True)
        return
    if scenario == "oversize":
        print("x" * 65537, flush=True)
        return
    if scenario == "timeout":
        time.sleep(8)
        return
    reply(init, {"protocolVersion": 1})
    if scenario == "initialize-only":
        assert sys.stdin.read() == ""
        return
    assert scenario == "stream"
    new = read()
    assert new["method"] == "session/new"
    assert new["params"]["mcpServers"] == []
    reply(new, {"sessionId": "fixture"})
    prompt = read()
    assert prompt["method"] == "session/prompt"
    assert prompt["params"]["sessionId"] == "fixture"
    update("agent_message_chunk", content={"type": "text", "text": "Working"})
    update("tool_call", toolCallId="fixture-tool", title="Inspect", status="in_progress")
    send({"jsonrpc": "2.0", "id": "permission", "method": "session/request_permission", "params": {
        "sessionId": "fixture", "toolCall": {"title": "Pretend operation"},
        "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]
    }})
    permission = read()
    assert permission["id"] == "permission"
    assert permission["result"]["outcome"]["outcome"] == "cancelled"
    cancel = read()
    assert cancel["method"] == "session/cancel"
    assert cancel["params"]["sessionId"] == "fixture"
    update("agent_message_chunk", content={"type": "text", "text": "late"})
    reply(prompt, {"stopReason": "cancelled"})
    assert sys.stdin.read() == ""


if __name__ == "__main__":
    main()
