"""Fixed response envelope peer, not a CAD engine."""
import json
import sys
import time

scenario = sys.argv[1]
if scenario == "early-oversize":
    sys.stdout.buffer.write(b'x' * 65537)
    sys.stdout.buffer.flush()
    time.sleep(20)
    sys.exit(0)
for raw in sys.stdin.buffer:
    req = json.loads(raw)
    ident = req["id"]
    cmd = req["params"]["arguments"]["command"]
    assert req["jsonrpc"] == "2.0" and req["method"] == "tools/call"
    assert req["params"]["name"] == "execute"
    assert (ident, cmd) in ((1,"solid.box"),(2,"inspect.measure"))
    payload = ({"created_bodies":["FixtureBody"]} if ident == 1 else {"body_count":1})
    response = {"jsonrpc":"2.0","id":ident,"result":{"structuredContent":{"result":payload}}}
    if scenario in ("success","fresh-recovery"):
        print(json.dumps(response),flush=True)
        continue
    if scenario == "late-duplicate":
        print(json.dumps(response),flush=True)
        print(json.dumps(response),flush=True)
        continue
    if scenario == "duplicate-key":
        line = '{"jsonrpc":"2.0","id":1,"id":1,"result":{}}'
    elif scenario == "escaped-key":
        line = r'{"jsonrpc":"2.0","id":1,"\u0069d":1,"result":{}}'
    elif scenario == "nested-key":
        line = '{"jsonrpc":"2.0","id":1,"result":{"structuredContent":{"result":{"x":1,"x":2}}}}'
    elif scenario == "wrong-id":
        response["id"] = 2
        line = json.dumps(response)
    elif scenario == "string-id":
        response["id"] = "1"
        line = json.dumps(response)
    elif scenario == "wrong-version":
        response["jsonrpc"] = "1.0"
        line = json.dumps(response)
    elif scenario == "both-result-error":
        response["error"] = {"code":-1,"message":"fixture"}
        line = json.dumps(response)
    elif scenario == "notification":
        line = '{"jsonrpc":"2.0","method":"notifications/progress","params":{}}'
    elif scenario == "batch":
        line = json.dumps([response])
    elif scenario == "invalid-json":
        line = '{"jsonrpc":'
    elif scenario == "bad-structured":
        response["result"]["structuredContent"]["result"] = []
        line = json.dumps(response)
    elif scenario == "bad-error-flag":
        response["result"]["isError"] = "false"
        line = json.dumps(response)
    elif scenario == "rpc-error":
        line = json.dumps({"jsonrpc":"2.0","id":1,"error":{"code":-1,"message":"fixture"}})
    elif scenario == "tool-error":
        response["result"]["isError"] = True
        line = json.dumps(response)
    elif scenario == "native-error":
        payload["error"] = "fixture"
        line = json.dumps(response)
    else:
        raise AssertionError(scenario)
    print(line,flush=True)
    # Any later input is an erroneous request; owner must kill this peer.
    for _ in sys.stdin.buffer:
        raise AssertionError("request after protocol failure")
    break
