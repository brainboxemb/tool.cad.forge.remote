"""Deterministic MCP stdio peer. Never launches or emulates a CAD engine."""
import json
import os
from pathlib import Path
import sys
import time

scenario = sys.argv[1]
if scenario == "stderr-exit":
    print("Fixture connection refused; token=" + "a" * 64, file=sys.stderr, flush=True)
    sys.exit(1)
for line in sys.stdin:
    message = json.loads(line)
    method = message["method"]
    if "id" not in message:
        continue
    if method == "initialize":
        result = {"protocolVersion": "bad" if scenario == "bad-protocol" else "2025-06-18"}
    elif method == "tools/list":
        names = (["execute", "open", "documents"] if scenario.startswith("native-")
                 else ["forge-preview.status", "forge-preview.build-source"])
        if scenario.startswith("native-") and scenario != "native-no-version":
            names.append("version")
        if scenario == "missing-tool":
            names.pop()
        result = {"tools": [{"name": name} for name in names]}
    elif method == "tools/call":
        args = message["params"]
        if args["name"] == "version":
            assert args["arguments"] == {}
            result = {"structuredContent": {"result": {
                "version": None if scenario == "native-bad-version" else "0.53.0-fixture",
                "commit":"fixture-commit",
                "mode":"headless" if scenario == "native-headless-version" else "app"}}}
        elif args["name"] == "execute":
            command = args["arguments"]["command"]
            if command == "document.revision":
                payload = {"document_id": "stub-native",
                           "revision": "bad" if scenario == "native-invalid-revision" else 7}
            elif command == "inspect.measure":
                payload = {"stub": True}
            else:
                raise AssertionError(command)
            if scenario == "native-foreign-active-scope" and command == "document.revision":
                result = {"isError": True, "structuredContent": {"result": "active design is outside caller folders"}}
            else:
                result = {"isError": scenario == "native-error", "structuredContent": {"result": payload}}
        elif args["name"] == "forge-preview.status":
            result = {"structuredContent": {"document_id": "stub-document", "revision": "stub-revision"}}
        elif args["name"] == "forge-preview.build-source":
            assert args["arguments"]["document_id"] == "stub-document"
            assert args["arguments"]["revision"] == "stub-revision"
            assert args["arguments"]["source"]
            # Test-only handshake; no timing race with the native close event.
            release = os.environ.get("FORGE_TEST_CLOSE_RELEASE")
            if release:
                deadline = time.monotonic() + 20
                while not Path(release).is_file():
                    if time.monotonic() >= deadline:
                        raise TimeoutError("Close acceptance did not release the stub")
                    time.sleep(.025)
            result = {"isError": scenario == "reject-build", "content": [{"type": "text", "text": "stub result"}]}
        else:
            raise AssertionError(args)
    else:
        raise AssertionError(method)
    print(json.dumps({"jsonrpc": "2.0", "method": "notifications/progress", "params": {}}), flush=True)
    print(json.dumps({"jsonrpc": "2.0", "id": message["id"] + (scenario == "wrong-id"),
                      "result": result}), flush=True)
