"""Run the actual experimental publication fixture with an isolated real desktop."""

import json
import os
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def main() -> None:
    """Qualify the isolated desktop using the selected WASM runtime and native host."""
    binary, module, cli, desktop, report = map(Path, sys.argv[1:6])
    editor = sys.argv[6:] == ["--editor"]
    if sys.argv[6:] and not editor:
        raise ValueError("Unexpected desktop fixture argument")
    with tempfile.TemporaryDirectory(prefix="wasm-publication-") as directory:
        root = Path(directory)
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        control = root / "control"
        env = dict(
            os.environ,
            SOLIDCRAFT_CONTROL_DIR=str(control),
            XDG_CONFIG_HOME=str(root / "config"),
            XDG_DATA_HOME=str(root / "data"),
            XDG_CACHE_HOME=str(root / "cache"),
            WINIT_UNIX_BACKEND="x11",
        )
        if os.name == "nt":
            env["APPDATA"] = str(root / "config")
            env["LOCALAPPDATA"] = str(root / "data")
        env.pop("SOLIDCRAFT_CONTROL_TOKEN", None)
        with Path(
            "build/logs/wasm-editor-desktop.log"
            if editor
            else "build/logs/wasm-publication-desktop.log"
        ).open("w", encoding="utf-8") as log:
            host = subprocess.Popen(
                [str(desktop), "--control", str(port)],
                env=env,
                stdout=log,
                stderr=subprocess.STDOUT,
            )
            try:
                deadline = time.monotonic() + 60
                while True:
                    if host.poll() is not None:
                        raise RuntimeError(
                            "Publication desktop exited before control startup"
                        )
                    try:
                        token = (
                            (control / f"{port}.token")
                            .read_text(encoding="utf-8")
                            .strip()
                        )
                        if not token:
                            raise ValueError("Token not ready")
                        with socket.create_connection(
                            ("127.0.0.1", port), timeout=2
                        ) as sock:
                            sock.sendall(
                                json.dumps(
                                    {
                                        "id": 1,
                                        "method": "document.revision",
                                        "params": {},
                                        "token": token,
                                    }
                                ).encode()
                                + b"\n"
                            )
                            with sock.makefile("rb") as stream:
                                reply = json.loads(stream.readline(1024 * 1024))
                        if reply.get("ok"):
                            break
                    except (OSError, ValueError):
                        pass
                    if time.monotonic() >= deadline:
                        raise TimeoutError("Publication desktop startup")
                    time.sleep(0.2)
                if editor:
                    from .wasm_editor import qualify

                    qualify(binary, cli, port, token, report, env, root)
                else:
                    subprocess.run(
                        [
                            str(binary),
                            "--publication",
                            str(module),
                            str(cli),
                            str(port),
                            str(report),
                        ],
                        env=env,
                        check=True,
                        timeout=180,
                    )
            finally:
                if host.poll() is None:
                    host.terminate()
                    try:
                        host.wait(timeout=10)
                    except subprocess.TimeoutExpired:
                        host.kill()
                        host.wait(timeout=10)


if __name__ == "__main__":
    main()
