"""Early actual Windows project UI diagnostic; no CAD session or model Run."""

import hashlib
import json
import os
import queue
import secrets
import socket
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

from .desktop_controls import click_control, focus_editor
from .wasm_editor import (
    create_project_fixture,
    qualify_project_controls,
    retain_editor_failure,
    wait,
)


def main() -> None:
    """Check the exact integrated executable before expensive CAD qualification."""
    if os.name != "nt":
        raise ValueError("This diagnostic requires the actual Windows desktop")
    binary = Path(sys.argv[1]).resolve(strict=True)
    output = Path(sys.argv[2]).resolve()
    output.mkdir(parents=True, exist_ok=True)
    binary_sha = hashlib.sha256(binary.read_bytes()).hexdigest()
    identity = json.loads(
        subprocess.check_output([str(binary), "--version-json"], timeout=15)
    )
    token = secrets.token_hex(32)
    with tempfile.TemporaryDirectory(prefix="project-ui-preflight-") as directory:
        root = Path(directory)
        workspace = root / "source"
        workspace.mkdir()
        entry, helper, entry_bytes, helper_bytes = create_project_fixture(workspace)
        descriptor = workspace / "proj.yml"
        descriptor_bytes = descriptor.read_bytes()
        env = dict(
            os.environ,
            APPDATA=str(root / "config"),
            LOCALAPPDATA=str(root / "data"),
            FORGE_REMOTE_CONTROL_TOKEN=token,
            FORGE_REMOTE_WORKSPACE=str(workspace),
            SOLIDCRAFT_CONTROL_DIR=str(root / "control"),
        )
        env.pop("SOLIDCRAFT_CONTROL_TOKEN", None)
        env.pop("FORGE_REMOTE_CLI", None)
        env.pop("FORGE_REMOTE_CAD_PORT", None)
        with (output / "editor.log").open("w", encoding="utf-8") as log:
            process = subprocess.Popen(
                [str(binary)],
                env=env,
                stdout=subprocess.PIPE,
                stderr=log,
                text=True,
                bufsize=1,
            )
            lines = queue.Queue()

            def read_stdout():
                for line in process.stdout:
                    if line.startswith("FORGE_REMOTE_CONTROL_PORT="):
                        lines.put(int(line.partition("=")[2]))
                lines.put(None)

            threading.Thread(target=read_stdout, daemon=True).start()
            rpc = None
            phase = "startup"
            try:
                port = lines.get(timeout=60)
                assert port is not None, "Editor exited before control startup"
                request_id = 0

                def rpc(method, params=None):
                    nonlocal request_id
                    request_id += 1
                    request = {
                        "jsonrpc": "2.0",
                        "id": request_id,
                        "method": method,
                        "params": params or {},
                        "token": token,
                    }
                    with socket.create_connection(
                        ("127.0.0.1", port), timeout=10
                    ) as sock:
                        sock.sendall(json.dumps(request).encode() + b"\n")
                        with sock.makefile("rb") as stream:
                            response = json.loads(stream.readline(16 * 1024 * 1024))
                    assert response["id"] == request_id
                    assert "error" not in response, method
                    return response["result"]

                def click(name):
                    nonlocal phase
                    phase = name
                    print(f"Project preflight local click: {name}", flush=True)
                    click_control(rpc, focus_editor(process.pid), name, timeout=20)

                wait(lambda: rpc("ui.state"), lambda v: v["frame"] > 0)
                info = rpc("app.info")
                assert info["instance"] == process.pid
                assert info["build_identity"] == identity
                assert rpc("connection.status")["mode"] == "native"
                click("execution.set_mode")
                click("ui.execution_mode.wasm-preview")
                wait(
                    lambda: rpc("connection.status"),
                    lambda v: v["mode"] == "wasm-preview",
                    label="local WASM mode selection",
                )
                before_connection = rpc("connection.status")
                assert before_connection["state"] == "disconnected"
                before_build = rpc("build.status")
                assert before_build["state"] == "idle"
                qualify_project_controls(rpc, click, entry, entry_bytes)
                assert rpc("connection.status") == before_connection
                assert rpc("build.status") == before_build
                assert entry.read_bytes() == entry_bytes
                assert helper.read_bytes() == helper_bytes
                assert descriptor.read_bytes() == descriptor_bytes
                assert hashlib.sha256(binary.read_bytes()).hexdigest() == binary_sha
                (output / "result.json").write_text(
                    json.dumps(
                        {
                            "result": "passed",
                            "scope": "actual Windows project UI, no CAD",
                            "binary_sha256": binary_sha,
                            "build_identity": identity,
                            "settings_loaded": True,
                            "explorer_loaded": True,
                            "no_cad": True,
                        },
                        indent=2,
                    ),
                    encoding="utf-8",
                )
            except Exception:
                if rpc is not None:
                    retain_editor_failure(rpc, output, phase)
                raise
            finally:
                if process.poll() is None:
                    process.terminate()
                    try:
                        process.wait(timeout=10)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait(timeout=10)


if __name__ == "__main__":
    main()
