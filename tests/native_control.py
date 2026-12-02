"""Smoke test of the actual native editor's shared command dispatcher."""
import json
import os
import queue
import secrets
import socket
import subprocess
import sys
import threading
import time


def main():
    token = secrets.token_hex(32)
    env = dict(os.environ, FORGE_REMOTE_CONTROL_TOKEN=token)
    process = subprocess.Popen([sys.argv[1]], env=env, stdout=subprocess.PIPE,
                               text=True, bufsize=1)
    lines = queue.Queue()

    def read_stdout():
        for line in process.stdout:
            lines.put(line)
        lines.put(None)

    threading.Thread(target=read_stdout, daemon=True).start()
    try:
        deadline = time.monotonic() + 60
        while True:
            line = lines.get(timeout=max(0.1, deadline - time.monotonic()))
            if line is None:
                raise RuntimeError("Editor exited before control startup")
            if line.startswith("FORGE_REMOTE_CONTROL_PORT="):
                port = int(line.partition("=")[2])
                break
            if time.monotonic() >= deadline:
                raise TimeoutError("Control startup")
        request_id = 0

        def rpc(method, params=None, *, credential=token, error=None):
            nonlocal request_id
            request_id += 1
            request = {"jsonrpc": "2.0", "id": request_id, "method": method,
                       "params": params or {}, "token": credential}
            with socket.create_connection(("127.0.0.1", port), timeout=10) as sock:
                sock.sendall(json.dumps(request).encode() + b"\n")
                with sock.makefile("rb") as stream:
                    response = json.loads(stream.readline(1024 * 1024))
            assert response["id"] == request_id, response
            if error is not None:
                assert response["error"]["code"] == error, response
                return None
            assert "error" not in response, response
            return response["result"]

        assert rpc("app.info")["instance"] == process.pid
        rpc("app.info", credential="wrong", error=-32001)
        rpc("does.not.exist", error=-32601)
        commands = {entry["id"]: entry for entry in rpc("app.commands")}
        assert commands["build.start"]["enabled"] is False
        assert commands["editor.set_source"]["remote"] is True
        assert commands["connection.configure"]["remote"] is False
        rpc("connection.configure", error=-32002)
        rpc("build.start", error=-32000)
        source = "from forge import Box\n# café\n\ndef build():\n    return Box(20, 10, 5)\n"
        assert rpc("editor.set_source", {"source": source, "expected_revision": 0,
                                         "replace_dirty": False})["revision"] == 1
        assert rpc("editor.get_source") == {"source": source, "revision": 1, "dirty": True}
        rpc("editor.set_source", {"source": "", "expected_revision": 0,
                                  "replace_dirty": True}, error=-32000)
        rpc("ui.set_theme", {"dark": False})
        # The controls must have been observed in a real window frame, not synthesized.
        state = rpc("ui.state")
        controls = {entry["command"]: entry for entry in state["controls"]}
        for name in ("build.start", "editor.set_source", "connection.connect"):
            assert controls[name]["rect"]["width"] > 0, controls
            assert controls[name]["rect"]["height"] > 0, controls
        assert not controls["build.start"]["enabled"], controls
        assert rpc("build.status")["state"] == "idle"
        print(json.dumps({"result": "pass", "commands": sorted(commands),
                          "ui_state": state}, indent=2))
    finally:
        process.terminate()
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


if __name__ == "__main__":
    main()
