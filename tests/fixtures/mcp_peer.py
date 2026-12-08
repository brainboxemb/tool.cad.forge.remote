"""Deterministic MCP stdio peer. Never launches or emulates a CAD engine."""
import json
import os
from pathlib import Path
import sys
import time

scenario = sys.argv[1]
published_path = None
parameter_read = False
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
        if scenario.startswith("native-") and scenario not in ("native-no-version", "native-refresh-missing-version"):
            names.append("version")
        if scenario == "missing-tool":
            names.pop()
        result = {"tools": [{"name": name} for name in names]}
    elif method == "tools/call":
        args = message["params"]
        if args["name"] == "version":
            assert args["arguments"] == {}
            if scenario.startswith("native-publication-") and published_path is None:
                result = {"isError": True, "structuredContent": {
                    "result": "active design is outside caller folders"}}
            else:
                result = {"structuredContent": {"result": {
                    "version": None if scenario == "native-bad-version" else "0.53.0-fixture",
                    "commit": "changed-commit" if (scenario == "native-publication-changed-build" or (scenario == "native-refresh-changed-build" and parameter_read)) else "fixture-commit",
                    "mode": "headless" if scenario == "native-headless-version" else "app"}}}
        elif args["name"] == "open" and scenario.startswith("native-publication-"):
            assert published_path is None
            assert args["arguments"]["new_tab"] is True
            published_path = args["arguments"]["path"]
            assert Path(published_path).read_bytes() == b"verified"
            result = {"structuredContent": {"result": {"opened": True}}}
        elif args["name"] == "execute":
            command = args["arguments"]["command"]
            if command == "document.revision":
                payload = {"document_id": "stub-published" if published_path else "stub-native",
                           "revision": "bad" if scenario == "native-invalid-revision" else (8 if published_path or (scenario == "native-refresh-stale" and parameter_read) else 7)}
            elif command == "document.list" and published_path:
                payload = {"active_document_id": "stub-published", "documents": [
                    {"document_id": "stub-published", "active": True, "path": published_path}]}
            elif command == "parameters.list" and (published_path or scenario.startswith("native-refresh-")):
                if scenario.startswith("native-refresh-"):
                    assert args["arguments"]["params"] == {"filter": "all"}
                    parameter_read = True
                payload = {"parameters": None if scenario == "native-refresh-invalid" else []}
            elif command == "inspect.measure":
                payload = {"stub": True}
            else:
                raise AssertionError(command)
            if (scenario == "native-foreign-active-scope" and command == "document.revision"
                    or scenario.startswith("native-publication-") and published_path is None):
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
