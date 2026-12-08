"""Smoke test of the actual native editor's shared command dispatcher."""

import base64
import json
import os
import queue
import secrets
import shlex
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

from buildctl.solidcraft_host import executable

from .paths import FIXTURES
from .x11_close import request_close
from .x11_controls import click_control as click_stable_control


def main() -> None:
    """Run the native desktop end-to-end control qualification."""
    token = secrets.token_hex(32)
    env = dict(os.environ, FORGE_REMOTE_CONTROL_TOKEN=token)
    host = None
    workspace = tempfile.TemporaryDirectory(prefix="remote-ci-")
    source_workspace = Path(workspace.name) / "source"
    source_workspace.mkdir()
    env["FORGE_REMOTE_WORKSPACE"] = str(source_workspace)
    cad_port = None
    cad_token = None
    native_host = "--solidcraft" in sys.argv
    if native_host:
        root = Path(sys.argv[sys.argv.index("--solidcraft") + 1])
        cli, desktop = (
            executable(root, name) for name in ("solidcraft-cli", "solidcraft")
        )
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            cad_port = sock.getsockname()[1]
        # Exercise the normal desktop token-file discovery path, not an injected token.
        env.pop("SOLIDCRAFT_CONTROL_TOKEN", None)
        control_dir = Path(workspace.name) / "control"
        # Deterministic local ACP peer for the combined native + Assistant gate.
        agent_dir = Path(workspace.name) / "agent-fixture"
        agent_dir.mkdir()
        adapter = agent_dir / "codex-acp"
        peer = FIXTURES / "acp_chat_peer.py"
        adapter.write_text(
            f"#!{sys.executable}\n" + peer.read_text(encoding="utf-8"), encoding="utf-8"
        )
        adapter.chmod(0o700)
        from .reference_expectations import write_reference_expectations

        write_reference_expectations(adapter.parent)
        adapter.with_suffix(".expected_cwd").write_text(
            str(Path(sys.argv[1]).resolve().parent), encoding="utf-8"
        )
        env["PATH"] = str(agent_dir) + os.pathsep + env.get("PATH", "")
        env.update(
            FORGE_REMOTE_CLI=str(cli),
            FORGE_REMOTE_CAD_PORT=str(cad_port),
            SOLIDCRAFT_CONTROL_DIR=str(control_dir),
            XDG_CONFIG_HOME=str(Path(workspace.name) / "config"),
            XDG_DATA_HOME=str(Path(workspace.name) / "data"),
            XDG_CACHE_HOME=str(Path(workspace.name) / "cache"),
        )
    if not native_host:
        # Project settings fixture is independent of the stub CAD execution.
        descriptor = source_workspace / "proj.yml"
        descriptor.write_text("schema: 1\nentry: model.py\n", encoding="utf-8")
        # The real MCP client talks to the same deterministic stdio peer as the core tests.
        # This is explicitly a stub scenario, not native geometry acceptance.
        peer = FIXTURES / "mcp_peer.py"
        fake_cli = Path(workspace.name) / "stub-cli"
        fake_cli.write_text(
            "#!/bin/sh\nexec "
            + shlex.quote(sys.executable)
            + " -u "
            + shlex.quote(str(peer))
            + " success\n",
            encoding="utf-8",
        )
        fake_cli.chmod(0o700)
        env["FORGE_REMOTE_CLI"] = str(fake_cli)
        release = Path(workspace.name) / "close-release"
        env["FORGE_TEST_CLOSE_RELEASE"] = str(release)
    process = subprocess.Popen(
        [sys.argv[1]], env=env, stdout=subprocess.PIPE, text=True, bufsize=1
    )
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
            request = {
                "jsonrpc": "2.0",
                "id": request_id,
                "method": method,
                "params": params or {},
                "token": credential,
            }
            with socket.create_connection(("127.0.0.1", port), timeout=10) as sock:
                sock.sendall(json.dumps(request).encode() + b"\n")
                with sock.makefile("rb") as stream:
                    response = json.loads(stream.readline(9 * 1024 * 1024))
            assert response["id"] == request_id, response
            if error is not None:
                assert response["error"]["code"] == error, response
                return None
            assert "error" not in response, response
            return response["result"]

        info = rpc("app.info")
        assert info["instance"] == process.pid
        version_text = subprocess.check_output(
            [sys.argv[1], "--version"], text=True, timeout=10
        ).strip()
        assert version_text.startswith(
            f"Forge CAD Remote {info['version']}-dev · {info['revision']} · CBPF "
        )
        identity = json.loads(
            subprocess.check_output(
                [sys.argv[1], "--version-json"], text=True, timeout=10
            )
        )
        assert identity == info["build_identity"]
        assert identity["remote_commit"].startswith(info["revision"])
        assert identity["forge"]["step"].startswith("step")
        expected_revision = subprocess.check_output(
            ["git", "rev-parse", "--short=12", "HEAD"], text=True
        ).strip()
        assert info["revision"] == expected_revision, info
        assert info["native_runtime"] is native_host
        rpc("app.info", credential="wrong", error=-32001)
        rpc("does.not.exist", error=-32601)
        commands = {entry["id"]: entry for entry in rpc("app.commands")}
        assert commands["build.start"]["enabled"] is False
        assert commands["build.start"]["label"] == "Run"
        assert rpc("connection.status")["port"] == (cad_port if native_host else 27878)
        assert commands["editor.set_source"]["remote"] is True
        assert commands["connection.configure"]["remote"] is False
        assert commands["editor.open"]["remote"] is True
        assert commands["editor.save_as"]["remote"] is True
        rpc("connection.configure", error=-32002)
        rpc("build.start", error=-32000)
        source = (
            "from cbpf import Box\n# café\n\ndef build():\n    return Box(20, 10, 5)\n"
        )
        assert (
            rpc(
                "editor.set_source",
                {"source": source, "expected_revision": 0, "replace_dirty": False},
            )["revision"]
            == 1
        )
        assert rpc("editor.get_source") == {
            "source": source,
            "revision": 1,
            "dirty": True,
        }
        rpc(
            "editor.set_source",
            {"source": "", "expected_revision": 0, "replace_dirty": True},
            error=-32000,
        )
        rpc(
            "editor.open", {"path": "existing.py"}, error=-32000
        )  # missing file; dirty tab preserved
        rpc("editor.save_as", {"path": "../escape.py"}, error=-32000)
        assert rpc("editor.save_as", {"path": "model.py"})["dirty"] is False
        assert (source_workspace / "model.py").read_bytes() == source.encode()
        rpc("editor.save_as", {"path": "model.py"}, error=-32000)
        rpc("editor.open", {"path": "model.py"})
        assert rpc("editor.get_source") == {
            "source": source,
            "revision": 1,
            "dirty": False,
        }
        rpc("ui.set_theme", {"dark": False})
        # The controls must have been observed in a real window frame, not synthesized.
        state = rpc("ui.state")
        controls = {entry["command"]: entry for entry in state["controls"]}
        for name in ("build.start", "editor.set_source", "connection.connect"):
            assert controls[name]["rect"]["width"] > 0, controls
            assert controls[name]["rect"]["height"] > 0, controls
        assert not controls["build.start"]["enabled"], controls
        assert rpc("build.status")["state"] == "idle"

        def wait_for(action, predicate, seconds=120):
            deadline = time.monotonic() + seconds
            while time.monotonic() < deadline:
                value = action()
                if predicate(value):
                    return value
                time.sleep(0.2)
            raise TimeoutError("Expected state not reached")

        def focus_editor():
            # Xvfb has no window manager; ensure our actual window is visible and raised.
            window = subprocess.check_output(
                [
                    "xdotool",
                    "search",
                    "--onlyvisible",
                    "--pid",
                    str(process.pid),
                    "--name",
                    "^Forge CAD Remote ",
                ],
                text=True,
            ).splitlines()[0]
            subprocess.run(
                ["xdotool", "windowraise", window, "windowfocus", window], check=True
            )
            return window

        def screenshot(filename):
            focus_editor()
            ticket = rpc("ui.screenshot")
            result = wait_for(
                lambda: rpc(
                    "ui.screenshot_status", {"capture_id": ticket["capture_id"]}
                ),
                lambda v: v["state"] != "running",
                25,
            )
            assert result["state"] == "success", result
            image = result["image"]
            data = base64.b64decode(image["base64"], validate=True)
            assert data[:8] == b"\x89PNG\r\n\x1a\n"
            assert struct.unpack(">II", data[16:24]) == (
                image["width"],
                image["height"],
            )
            assert image["width"] > 100 and image["height"] > 100
            Path(filename).write_bytes(data)
            return {
                "width": image["width"],
                "height": image["height"],
                "file": filename,
            }

        # Click the actual Copy output button; read the system clipboard independently.
        window = focus_editor()

        def click_control(name):
            # SolidCraft may be in front after a native Run. Raise and focus the actual editor before every pointer action.
            window = focus_editor()
            if name.startswith("ui.close_"):
                click_stable_control(rpc, window, name)
                return
            rect = next(
                c["rect"] for c in rpc("ui.state")["controls"] if c["command"] == name
            )
            subprocess.run(
                [
                    "xdotool",
                    "mousemove",
                    "--window",
                    window,
                    str(int(rect["x"] + rect["width"] / 2)),
                    str(int(rect["y"] + rect["height"] / 2)),
                    "click",
                    "1",
                ],
                check=True,
            )

        click_control("ui.copy_output")

        def clipboard_text():
            try:
                return subprocess.check_output(
                    ["xclip", "-selection", "clipboard", "-o"],
                    text=True,
                    timeout=3,
                    stderr=subprocess.DEVNULL,
                )
            except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
                return ""

        clipboard = wait_for(clipboard_text, lambda v: "Opened local source" in v, 10)
        # Discover and copy the actual Help > About dialog, rather than only testing RPC metadata.
        click_control("ui.help_menu")
        wait_for(
            lambda: rpc("ui.state"),
            lambda v: any(c["command"] == "ui.about" for c in v["controls"]),
            10,
        )
        click_control("ui.about")
        wait_for(
            lambda: rpc("ui.state"),
            lambda v: v["about_open"]
            and any(c["command"] == "ui.about_copy" for c in v["controls"]),
            10,
        )
        about_screenshot = screenshot("native-about.png")
        print(
            "About controls:",
            json.dumps(
                [
                    c
                    for c in rpc("ui.state")["controls"]
                    if c["command"].startswith("ui.about")
                ]
            ),
            flush=True,
        )
        click_control("ui.about_copy")
        about_clipboard = wait_for(
            clipboard_text,
            lambda v: identity["remote_commit"] in v and identity["archive_id"] in v,
            10,
        )
        assert json.loads(about_clipboard) == identity
        click_control("ui.about_close")
        wait_for(lambda: rpc("ui.state"), lambda v: not v["about_open"], 10)
        # The human reference uses the same pinned contract, never source execution.
        reference_source = rpc("editor.get_source")
        click_control("ui.help_menu")
        wait_for(
            lambda: rpc("ui.state"),
            lambda v: any(c["command"] == "ui.reference_open" for c in v["controls"]),
            10,
        )
        click_control("ui.reference_open")
        browser = wait_for(
            lambda: rpc("ui.state"),
            lambda v: v["reference_browser"]["open"]
            and any(c["command"] == "ui.reference_search" for c in v["controls"]),
            10,
        )
        assert browser["reference_browser"]["identity"]["status"] == "matched"
        assert browser["reference_browser"]["identity"]["forge"] == identity["forge"]
        click_control("ui.reference_search")
        subprocess.run(["xdotool", "type", "Box"], check=True)
        wait_for(
            lambda: rpc("ui.state"),
            lambda v: v["reference_browser"]["query"] == "Box"
            and any(
                c["command"] == "ui.reference_item.primitives3d.box"
                for c in v["controls"]
            ),
            10,
        )
        click_control("ui.reference_item.primitives3d.box")
        browser = wait_for(
            lambda: rpc("ui.state"),
            lambda v: v["reference_browser"]["selected"] == "primitives3d.box"
            and any(c["command"] == "ui.reference_copy_syntax" for c in v["controls"]),
            10,
        )
        signature = browser["reference_browser"]["syntax"]
        assert signature.startswith("Box(length, width, height")
        click_control("ui.reference_copy_syntax")
        wait_for(clipboard_text, lambda v: v == signature, 10)
        screenshot("native-api-reference.png")
        click_control("ui.reference_close")
        wait_for(
            lambda: rpc("ui.state"), lambda v: not v["reference_browser"]["open"], 10
        )
        assert rpc("editor.get_source") == reference_source
        if not native_host:
            # Exercise the actual graphical path list against a real descriptor.
            click_stable_control(rpc, focus_editor(), "ui.project_settings")
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: v["project"]["loaded"]
                and not v["project"]["busy"]
                and v["explorer"]["loaded"],
                15,
            )
            click_stable_control(rpc, focus_editor(), "ui.project_add")
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: v["project"]["dirty"] and v["project"]["path_count"] == 1,
                10,
            )
            click_stable_control(rpc, focus_editor(), "ui.project_path.0")
            subprocess.run(["xdotool", "key", "ctrl+a"], check=True)
            subprocess.run(["xdotool", "type", "helpers/**"], check=True)
            click_stable_control(rpc, focus_editor(), "ui.project_save")
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: not v["project"]["busy"] and not v["project"]["dirty"],
                15,
            )
            assert "helpers/**" in descriptor.read_text(encoding="utf-8")
            screenshot("native-project-settings.png")
            click_stable_control(rpc, focus_editor(), "ui.project_close")
            wait_for(lambda: rpc("ui.state"), lambda v: not v["project"]["visible"], 10)
            click_stable_control(rpc, focus_editor(), "ui.project_settings")
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: v["project"]["visible"]
                and not v["project"]["busy"]
                and v["project"]["path_count"] == 1,
                15,
            )
            click_stable_control(rpc, focus_editor(), "ui.project_remove.0")
            click_stable_control(rpc, focus_editor(), "ui.project_save")
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: not v["project"]["busy"] and not v["project"]["dirty"],
                15,
            )
            assert "helpers/**" not in descriptor.read_text(encoding="utf-8")
            click_stable_control(rpc, focus_editor(), "ui.project_close")
            click_stable_control(rpc, focus_editor(), "ui.explorer_hide")
            descriptor.unlink()
            assert rpc("editor.get_source") == reference_source
            assert rpc("build.status")["state"] == "idle"
        # A separate X11 clipboard owner supplies text; paste using real keyboard input.
        saved = rpc("editor.get_source")
        first = rpc("editor.tabs")["active"]
        click_control("editor.new")
        tabs = wait_for(lambda: rpc("editor.tabs"), lambda v: len(v["tabs"]) == 2, 10)
        second = tabs["active"]
        assert second != first
        rpc(
            "editor.set_source",
            {
                "source": "stale",
                "expected_revision": saved["revision"],
                "replace_dirty": True,
            },
            error=-32000,
        )
        click_control("editor.set_source")
        pasted = "# external clipboard paste"
        subprocess.run(
            ["xclip", "-selection", "clipboard", "-i"],
            input=pasted,
            text=True,
            check=True,
        )
        subprocess.run(["xdotool", "key", "--clearmodifiers", "ctrl+v"], check=True)
        actual = wait_for(
            lambda: rpc("editor.get_source"), lambda v: v["source"] == pasted, 10
        )
        assert actual["dirty"]
        # Exercise local pointer actions, not a remote source-rewrite shortcut.
        mixed = "one = 1\n    # café\n\nlast = 2"
        commented = "# one = 1\n    # # café\n\n# last = 2"
        rpc(
            "editor.set_source",
            {
                "source": mixed,
                "expected_revision": actual["revision"],
                "replace_dirty": True,
            },
        )
        click_control("editor.set_source")
        subprocess.run(["xdotool", "key", "--clearmodifiers", "ctrl+a"], check=True)

        def selection_is_all(state):
            sel = state.get("source_selection")
            return sel is not None and sorted(sel.values()) == [0, len(mixed)]

        try:
            wait_for(lambda: rpc("ui.state"), selection_is_all, 10)
            click_control("ui.editor_comment")
            edited = wait_for(
                lambda: rpc("editor.get_source"), lambda v: v["source"] == commented, 10
            )
        except TimeoutError:
            print(
                "Comment probe source:",
                repr(rpc("editor.get_source")["source"]),
                "selection:",
                rpc("ui.state").get("source_selection"),
                flush=True,
            )
            raise
        assert edited["dirty"]
        assert rpc("build.status")["state"] == "idle"
        subprocess.run(["xdotool", "key", "--clearmodifiers", "ctrl+z"], check=True)
        wait_for(lambda: rpc("editor.get_source"), lambda v: v["source"] == mixed, 10)
        subprocess.run(
            ["xdotool", "key", "--clearmodifiers", "ctrl+shift+z"], check=True
        )
        wait_for(
            lambda: rpc("editor.get_source"), lambda v: v["source"] == commented, 10
        )

        # Explicitly verify selection remains across redo before uncomment.
        def selection_after_redo(state):
            sel = state.get("source_selection")
            return sel is not None and sorted(sel.values()) == [2, len(commented)]

        wait_for(lambda: rpc("ui.state"), selection_after_redo, 10)
        click_control("ui.editor_uncomment")
        restored = wait_for(
            lambda: rpc("editor.get_source"), lambda v: v["source"] == mixed, 10
        )
        assert rpc("build.status")["state"] == "idle"
        rpc(
            "editor.set_source",
            {
                "source": pasted,
                "expected_revision": restored["revision"],
                "replace_dirty": True,
            },
        )
        # Opening a third file must leave the unsaved second tab intact.
        (source_workspace / "third.py").write_text("# third file", encoding="utf-8")
        rpc("editor.open", {"path": "third.py"})
        third = rpc("editor.tabs")["active"]
        assert third not in (first, second)
        rpc("editor.select_tab", {"id": second})
        assert rpc("editor.get_source")["source"] == pasted
        rpc("editor.close_tab", {"id": third})
        rpc("editor.close_tab", {"id": second}, error=-32000)
        rpc("editor.save_as", {"path": "pasted.py"})
        rpc("editor.select_tab", {"id": first})
        assert rpc("editor.get_source")["source"] == saved["source"]
        rpc("editor.close_tab", {"id": second})
        assert rpc("build.status")["state"] == "idle"
        # Named region controls mutate actual Python bytes, not a hidden runtime filter.
        click_control("editor.new")
        region_tab = wait_for(
            lambda: rpc("editor.tabs"), lambda v: len(v["tabs"]) == 2, 10
        )["active"]
        region_source = (
            "value = 1\n# region Extra\n# café\nvalue += 5\n# endregion\nprint(value)\n"
        )
        region_off = "value = 1\n# region [disabled] Extra\n#| # café\n#| value += 5\n# endregion\nprint(value)\n"
        current = rpc("editor.get_source")
        rpc(
            "editor.set_source",
            {
                "source": region_source,
                "expected_revision": current["revision"],
                "replace_dirty": True,
            },
        )

        def checked(state, wanted):
            return any(
                c["command"] == "ui.region.1" and c.get("checked") is wanted
                for c in state["controls"]
            )

        wait_for(lambda: rpc("ui.state"), lambda v: checked(v, True), 10)
        click_control("ui.region.1")
        wait_for(
            lambda: rpc("editor.get_source"), lambda v: v["source"] == region_off, 10
        )
        wait_for(lambda: rpc("ui.state"), lambda v: checked(v, False), 10)
        subprocess.run(["xdotool", "key", "--clearmodifiers", "ctrl+z"], check=True)
        wait_for(
            lambda: rpc("editor.get_source"), lambda v: v["source"] == region_source, 10
        )
        subprocess.run(
            ["xdotool", "key", "--clearmodifiers", "ctrl+shift+z"], check=True
        )
        wait_for(
            lambda: rpc("editor.get_source"), lambda v: v["source"] == region_off, 10
        )
        rpc("editor.save_as", {"path": "region-disabled.py"})
        assert (
            source_workspace / "region-disabled.py"
        ).read_bytes() == region_off.encode()
        disabled_output = subprocess.check_output(
            [sys.executable, "-I", str(source_workspace / "region-disabled.py")],
            text=True,
        ).strip()
        assert disabled_output == "1"
        rpc("editor.close_tab", {"id": region_tab})
        rpc("editor.open", {"path": "region-disabled.py"})
        region_tab = rpc("editor.tabs")["active"]
        wait_for(lambda: rpc("ui.state"), lambda v: checked(v, False), 10)
        click_control("ui.region.1")
        wait_for(
            lambda: rpc("editor.get_source"), lambda v: v["source"] == region_source, 10
        )
        rpc("editor.save_as", {"path": "region-enabled.py"})
        assert (
            source_workspace / "region-enabled.py"
        ).read_bytes() == region_source.encode()
        enabled_output = subprocess.check_output(
            [sys.executable, "-I", str(source_workspace / "region-enabled.py")],
            text=True,
        ).strip()
        assert enabled_output == "6"
        rpc("editor.close_tab", {"id": region_tab})
        rpc("editor.select_tab", {"id": first})
        assert rpc("editor.get_source")["source"] == saved["source"]
        assert rpc("build.status")["state"] == "idle"
        region_evidence = {
            "disabled_output": disabled_output,
            "enabled_output": enabled_output,
            "exact_saved_roundtrip": True,
            "undo_redo": True,
            "reopened_disabled": True,
        }
        # Exercise the explicit collapse control and the real panel resize edge.
        initial_height = rpc("ui.state")["dock_height"]
        click_control("ui.dock_toggle")
        wait_for(
            lambda: rpc("ui.state"),
            lambda v: not v["dock_expanded"] and v["dock_height"] < 65,
            10,
        )
        click_control("ui.dock_toggle")
        expanded = wait_for(
            lambda: rpc("ui.state"),
            lambda v: v["dock_expanded"] and v["dock_height"] >= 145,
            10,
        )
        window = focus_editor()
        grip = next(
            c["rect"] for c in expanded["controls"] if c["command"] == "ui.dock_grip"
        )
        x, y = int(grip["x"] + grip["width"] / 2), int(grip["y"] + grip["height"] / 2)
        subprocess.run(
            [
                "xdotool",
                "mousemove",
                "--window",
                window,
                str(x),
                str(y),
                "mousedown",
                "1",
                "sleep",
                "0.2",
                "mousemove",
                "--window",
                window,
                str(x),
                str(y - 80),
                "sleep",
                "0.2",
                "mouseup",
                "1",
            ],
            check=True,
        )
        resized = wait_for(
            lambda: rpc("ui.state"),
            lambda v: v["dock_height"] > expanded["dock_height"] + 30,
            10,
        )
        evidence = {
            "result": "pass",
            "dock_initial": initial_height,
            "dock_resized": resized["dock_height"],
            "external_paste": pasted,
            "region_controls": region_evidence,
            "version": info["version"],
            "revision": info["revision"],
            "build_identity": identity,
            "commands": sorted(commands),
            "ui_state": state,
            "clipboard": clipboard,
            "about_screenshot": about_screenshot,
            "about_clipboard_matches": True,
            "editor_screenshot": screenshot("native-editor.png"),
        }
        # Capture both real rendered palettes without changing the existing light-mode flow.
        rpc("ui.set_theme", {"dark": True})
        wait_for(lambda: rpc("ui.state"), lambda v: v["dark"], 10)
        evidence["dark_editor_screenshot"] = screenshot("native-editor-dark.png")
        rpc("ui.set_theme", {"dark": False})
        wait_for(lambda: rpc("ui.state"), lambda v: not v["dark"], 10)
        assert (
            Path("native-editor.png").read_bytes()
            != Path("native-editor-dark.png").read_bytes()
        )
        if not native_host:
            # Exercise real pointer and keyboard input against the rendered controls.
            window = focus_editor()

            def click(name):
                rect = next(
                    c["rect"]
                    for c in rpc("ui.state")["controls"]
                    if c["command"] == name
                )
                x = int(rect["x"] + rect["width"] / 2)
                y = int(rect["y"] + min(rect["height"] / 2, 15))
                subprocess.run(
                    [
                        "xdotool",
                        "mousemove",
                        "--window",
                        window,
                        str(x),
                        str(y),
                        "click",
                        "1",
                    ],
                    check=True,
                )

            subprocess.run(["xdotool", "windowfocus", window], check=True)
            click("ui.set_theme")
            wait_for(lambda: rpc("ui.state"), lambda v: v["dark"], 10)
            click("editor.set_source")
            subprocess.run(
                ["xdotool", "key", "--clearmodifiers", "ctrl+End"], check=True
            )
            subprocess.run(
                ["xdotool", "type", "--clearmodifiers", "# typed"], check=True
            )
            typed = wait_for(
                lambda: rpc("editor.get_source"),
                lambda v: v["source"].endswith("# typed"),
                10,
            )
            assert typed["dirty"], typed
            # The UI-only binary must refuse Native execution rather than simulate a successful CAD build.
            click("connection.connect")
            wait_for(lambda: rpc("connection.status"), lambda v: v["state"] != "busy")
            assert rpc("connection.status")["state"] == "disconnected"
            rpc("execution.set_mode", {"mode": "plugin"})
            rpc("connection.connect")
            connected = wait_for(
                lambda: rpc("connection.status"),
                lambda v: v["state"] == "connected",
                15,
            )
            assert connected["document"]["document_id"] == "stub-document"
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: any(
                    c["command"] == "build.start" and c["enabled"]
                    for c in v["controls"]
                ),
                10,
            )
            click("build.start")
            # The deterministic peer waits for the close-test release file.
            # Observe the actual request trace while the operation is still pending.
            live = wait_for(
                lambda: rpc("ui.state"),
                lambda v: "→ tools/call forge-preview.build-source"
                in v["communication"],
                10,
            )
            assert rpc("build.status")["state"] == "running"
            assert (
                "← tools/call forge-preview.build-source" not in live["communication"]
            )
            evidence["live_communication_before_completion"] = True
            pending_row = next(
                r
                for r in live["communication_timeline"]["rows"]
                if r["operation"] == "tools/call forge-preview.build-source"
            )
            assert (
                pending_row["direction"] == "TX attempt"
                and pending_row["status"] == "pending"
            )
            assert pending_row["scope"] == "Desktop" and pending_row["id"] > 0
            assert not any(
                r["direction"] == "RX result"
                and r["id"] == pending_row["id"]
                and r["session"] == pending_row["session"]
                for r in live["communication_timeline"]["rows"]
            )
            click("ui.communication_tab")
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: v["output_tab"] == "communication",
                10,
            )
            evidence["communication_screenshot"] = screenshot(
                "native-communication-live.png"
            )
            # Keep the fake CAD request blocked: no release until the finally block below.
            before = rpc("ui.state")
            click("ui.set_theme")
            themed = wait_for(
                lambda: rpc("ui.state"), lambda v: v["dark"] != before["dark"], 10
            )
            assert themed["frame"] > before["frame"]
            assert rpc("build.status")["state"] == "running"
            click("ui.dock_toggle")
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: v["dock_expanded"] != themed["dock_expanded"],
                10,
            )
            assert rpc("build.status")["state"] == "running"
            click("ui.dock_toggle")
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: v["dock_expanded"] == themed["dock_expanded"],
                10,
            )
            evidence["ui_responsive_during_blocked_cad"] = {
                "theme": True,
                "dock": True,
                "frame_advanced": True,
                "worker_still_running": True,
            }
            try:
                wait_for(
                    lambda: rpc("build.status"), lambda v: v["state"] == "running", 10
                )
                request_close(focus_editor())
                prompt = wait_for(
                    lambda: rpc("ui.state"),
                    lambda v: v["close_prompt"]
                    and any(c["command"] == "ui.close_cancel" for c in v["controls"]),
                    10,
                )
                assert not any(
                    c["command"] in ("ui.close_save", "ui.close_discard")
                    for c in prompt["controls"]
                ), prompt
                assert process.poll() is None
                assert rpc("build.status")["state"] == "running"
                rpc("editor.new", error=-32000)
                click_control("ui.close_cancel")
                wait_for(lambda: rpc("ui.state"), lambda v: not v["close_prompt"], 10)
            finally:
                release.touch()
            evidence["busy_close"] = {
                "worker_remained_running": True,
                "close_cancelled": True,
            }
            built = wait_for(
                lambda: rpc("build.status"), lambda v: v["state"] == "success", 15
            )
            assert built["result"]["content"][0]["text"] == "stub result"
            complete = rpc("ui.state")["communication_timeline"]
            received = next(
                r
                for r in complete["rows"]
                if r["operation"] == pending_row["operation"]
                and r["direction"] == "RX result"
            )
            assert (
                received["id"] == pending_row["id"]
                and received["session"] == pending_row["session"]
            )
            assert (
                received["status"] == "ok"
                and received["duration_ms"] >= 0
                and received["elapsed_ms"] >= pending_row["elapsed_ms"]
            )
            evidence["structured_communication_correlation"] = True
            assert rpc("build.status")["job_id"] == 1
            assert rpc("connection.status")["state"] == "disconnected"
            evidence.update(
                {
                    "keyboard_source": typed,
                    "stub_build": built,
                    "stub_screenshot": screenshot("native-stub-build.png"),
                }
            )
        if native_host:
            # Prove a real missing listener fails explicitly, with a copyable diagnostic.
            rpc("connection.connect")
            disconnected = wait_for(
                lambda: rpc("connection.status"), lambda v: v["state"] != "busy"
            )
            assert disconnected["state"] == "disconnected", disconnected
            assert not {c["id"]: c for c in rpc("app.commands")}["build.start"][
                "enabled"
            ]
            click_control("ui.copy_output")
            connect_error = wait_for(
                clipboard_text, lambda v: f"127.0.0.1:{cad_port}" in v, 10
            )
            assert "failed" in connect_error.lower(), connect_error
            # Start the second GPU application only after proving editor rendering.
            # Keep its actual startup diagnostics in the CI evidence.
            with Path("build/logs/solidcraft-desktop.log").open(
                "w", encoding="utf-8"
            ) as host_log:
                host = subprocess.Popen(
                    [str(desktop), "--control", str(cad_port)],
                    env=env,
                    stdout=host_log,
                    stderr=subprocess.STDOUT,
                )

            def cad(method, params=None):
                with socket.create_connection(
                    ("127.0.0.1", cad_port), timeout=10
                ) as sock:
                    sock.sendall(
                        json.dumps(
                            {
                                "id": 1,
                                "method": method,
                                "params": params or {},
                                "token": cad_token,
                            }
                        ).encode()
                        + b"\n"
                    )
                    with sock.makefile("rb") as stream:
                        reply = json.loads(stream.readline(16 * 1024 * 1024))
                assert reply.get("ok"), reply
                return reply["result"]

            deadline = time.monotonic() + 60
            while True:
                if host.poll() is not None:
                    raise RuntimeError(
                        "SolidCraft desktop exited before control startup"
                    )
                try:
                    cad_token = (
                        (control_dir / f"{cad_port}.token")
                        .read_text(encoding="utf-8")
                        .strip()
                    )
                    if not cad_token:
                        raise ValueError("Control token file is not ready")
                    initial = cad("document.revision")
                    break
                except (OSError, ValueError, AssertionError):
                    if time.monotonic() >= deadline:
                        raise
                    time.sleep(0.2)
            sentinel = cad(
                "engine.execute",
                {
                    "command": "file.new",
                    "params": {"name": "Remote preview sentinel", "new_tab": True},
                },
            )
            cad(
                "engine.execute",
                {
                    "command": "solid.box",
                    "params": {"length": 7, "width": 8, "height": 9},
                },
            )
            initial = cad("document.revision")
            assert initial["document_id"] == sentinel["document_id"]
            original = cad(
                "engine.execute", {"command": "inspect.measure", "params": {}}
            )
            assert original["body_count"] == 1
            assert abs(original["bodies"][0]["volume_mm3"] - 504) < 0.001
            assert rpc("connection.status")["mode"] == "native"
            model = "from cbpf import Box\nmodel = Box(20,10,5)\n"
            rpc(
                "editor.set_source",
                {
                    "source": model,
                    "expected_revision": rpc("editor.get_source")["revision"],
                    "replace_dirty": True,
                },
            )
            rpc("connection.connect")
            connection = wait_for(
                lambda: rpc("connection.status"), lambda v: v["state"] != "busy"
            )
            assert connection["state"] == "connected", connection
            assert connection["document"]["document_id"] == initial["document_id"]
            independent_host = cad("ui.help")
            observed = connection["host_build"]
            assert observed["mode"] == "app", observed
            assert observed["version"] == independent_host["version"], observed
            assert observed["commit"] == (
                independent_host.get("commit") or "unknown"
            ), observed
            assert rpc("app.info")["build_identity"] == identity
            job = rpc("build.start")
            built = wait_for(
                lambda: rpc("build.status"), lambda v: v["state"] != "running", 220
            )
            assert built["job_id"] == job["job_id"] and built["state"] == "success", (
                built
            )
            assert built["result"]["mode"] == "native", built
            assert rpc("connection.status")["state"] == "connected", built
            assert rpc("connection.status")["host_build"] == observed
            assert "solid.box" in rpc("ui.state")["communication"]
            assert "parameters.list" in rpc("ui.state")["communication"]
            assert cad_token not in rpc("ui.state")["communication"]
            assert abs(built["result"]["build"]["volumes_mm3"][0] - 1000) < 0.001, built
            after = cad("document.revision")
            assert after["document_id"] != initial["document_id"], after
            measured = cad(
                "engine.execute", {"command": "inspect.measure", "params": {}}
            )
            # Native result is a separate observation of the running desktop, not the worker reply.
            assert measured["body_count"] == 1, measured
            assert abs(measured["bodies"][0]["volume_mm3"] - 1000) < 0.001, measured
            retained = built["result"]["geometry_measurement"]
            assert retained["body_count"] == measured["body_count"]
            assert retained["length_unit"] == "mm" and retained["volume_unit"] == "mm3"
            assert retained["bodies"][0]["closed"] == measured["bodies"][0]["closed"]
            assert (
                abs(
                    retained["bodies"][0]["volume_mm3"]
                    - measured["bodies"][0]["volume_mm3"]
                )
                < 0.001
            )
            assert retained["bodies"][0]["bbox"] == measured["bodies"][0]["bbox"]
            assert set(retained["bodies"][0]) == {
                "body_id",
                "closed",
                "volume_mm3",
                "bbox",
            }
            tabs = cad("engine.execute", {"command": "document.list", "params": {}})
            ids = {doc["document_id"] for doc in tabs["documents"]}
            assert {initial["document_id"], after["document_id"]} <= ids, tabs
            click_control("ui.communication_tab")
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: v["output_tab"] == "communication",
                10,
            )
            click_control("ui.copy_communication")
            copied_trace = wait_for(
                clipboard_text,
                lambda v: "solid.box" in v and "parameters.list" in v,
                10,
            )
            assert cad_token not in copied_trace
            first_design_path = Path(built["result"]["design_path"])
            first_design_bytes = first_design_path.read_bytes()
            # No manual reconnect or automatic execution on opening another Python model.
            fixture = FIXTURES / "models" / "parameter_box.py"
            (source_workspace / "parameter.py").write_bytes(fixture.read_bytes())
            rpc("editor.save_as", {"path": "first-run.py"})
            revision = rpc("editor.open", {"path": "parameter.py"})["revision"]
            assert rpc("connection.status")["state"] == "connected"
            assert rpc("build.status")["job_id"] == 1
            rpc("build.start")
            second = wait_for(
                lambda: rpc("build.status"), lambda v: v["state"] != "running", 220
            )
            assert second["state"] == "success", second
            assert second["job_id"] == 2
            second_revision = cad("document.revision")
            assert second_revision["document_id"] != after["document_id"]
            assert (
                second["result"]["connection"]["document_id"]
                == second_revision["document_id"]
            )
            second_tabs = cad(
                "engine.execute", {"command": "document.list", "params": {}}
            )
            expected_tabs = {
                initial["document_id"],
                after["document_id"],
                second_revision["document_id"],
            }
            actual_tabs = {doc["document_id"] for doc in second_tabs["documents"]}
            assert expected_tabs <= actual_tabs, second_tabs
            assert first_design_path.read_bytes() == first_design_bytes
            assert rpc("connection.status")["state"] == "connected"
            assert rpc("connection.status")["host_build"] == observed
            rows = rpc("ui.state")["parameters"]
            assert any(
                row["name"] == "width_mm" and row["display_value"] == 60 for row in rows
            ), rows
            independent_parameters = cad(
                "engine.execute",
                {"command": "parameters.list", "params": {"filter": "user"}},
            )
            assert independent_parameters["parameters"] == rows
            table = rpc("ui.state")["parameter_table"]
            assert (
                table
                == cad(
                    "engine.execute",
                    {"command": "parameters.list", "params": {"filter": "all"}},
                )["parameters"]
            )
            assert {r["name"] for r in table if r["source"] == "feature"} == {
                "d1",
                "d2",
                "d3",
            }
            assert any(r["name"] == "width_mm" and "d1" in r["used_by"] for r in table)
            second_measure = cad(
                "engine.execute", {"command": "inspect.measure", "params": {}}
            )
            assert second_measure["body_count"] == 1
            assert abs(second_measure["bodies"][0]["volume_mm3"] - 30780) < 0.001
            click_control("ui.parameters_tab")
            wait_for(
                lambda: rpc("ui.state"), lambda v: v["output_tab"] == "parameters", 10
            )
            click_control("ui.parameters_dimensions")
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: not any(
                    c["command"] == "ui.parameter.width_mm" for c in v["controls"]
                ),
                10,
            )
            click_control("ui.parameters_named")
            parameter_screenshot = screenshot("native-parameters.png")
            source_before = rpc("editor.get_source")
            original_design = cad("document.revision")

            def enter_width(value=80):
                # Require the real click and a newer released-pointer frame before
                # entering text. A missed input remains a hard fixture failure.
                click_stable_control(rpc, focus_editor(), "ui.parameter.width_mm")
                frame = rpc("ui.state")["frame"]
                wait_for(
                    lambda: rpc("ui.state"),
                    lambda v: v["frame"] > frame and not v["pointer_down"],
                    10,
                )
                subprocess.run(["xdotool", "key", "ctrl+a"], check=True)
                subprocess.run(
                    ["xdotool", "type", "--delay", "100", str(value)], check=True
                )
                subprocess.run(["xdotool", "key", "Return"], check=True)
                try:
                    wait_for(
                        lambda: rpc("ui.state"),
                        lambda v: v["parameter_pending"] == {"width_mm": value},
                        10,
                    )
                except TimeoutError:
                    state = rpc("ui.state")
                    print(
                        "Parameter entry failed:",
                        json.dumps(
                            {
                                "pending": state["parameter_pending"],
                                "block_reason": state["editor_block_reason"],
                                "controls": [
                                    c
                                    for c in state["controls"]
                                    if c["command"].startswith("ui.parameter")
                                ],
                            }
                        ),
                        flush=True,
                    )
                    screenshot("native-parameter-entry-failure.png")
                    raise

            enter_width()
            assert cad("document.revision") == original_design
            blocked = rpc("ui.state")["editor_block_reason"]
            assert "Unapplied parameter changes" in blocked
            assert "Apply or Revert pending" in blocked
            if rpc("ui.state")["incoming_mcp"] is not None:
                click_stable_control(rpc, focus_editor(), "ui.tools_menu")
                click_stable_control(rpc, focus_editor(), "ui.assistant_dialog")
                wait_for(
                    lambda: rpc("ui.state")["incoming_mcp"]["assistant"],
                    lambda value: value["open"],
                    15,
                )
                click_stable_control(rpc, focus_editor(), "ui.assistant_refresh")
                wait_for(
                    lambda: rpc("ui.state")["incoming_mcp"]["assistant"],
                    lambda value: value["scanned"],
                    15,
                )
                click_stable_control(rpc, focus_editor(), "ui.assistant_agent.codex")
                wait_for(
                    lambda: rpc("ui.state"),
                    lambda value: any(
                        c["command"] == "ui.assistant_connect" and not c["enabled"]
                        for c in value["controls"]
                    ),
                    15,
                )
                assert not rpc("ui.state")["incoming_mcp"]["enabled"]
                screenshot("native-pending-agent-block.png")
                click_stable_control(rpc, focus_editor(), "ui.assistant_close")
                wait_for(
                    lambda: rpc("ui.state")["incoming_mcp"]["assistant"],
                    lambda value: not value["open"],
                    15,
                )
            # Local Run remains accessible even while the remote build command is guarded.
            click_control("build.start")
            wait_for(lambda: rpc("ui.state"), lambda v: v["pending_run_confirm"], 10)
            click_control("ui.pending_run_cancel")
            wait_for(
                lambda: rpc("ui.state"), lambda v: not v["pending_run_confirm"], 10
            )
            assert rpc("ui.state")["parameter_pending"] == {"width_mm": 80}
            assert (
                rpc("build.status")["job_id"] == 2
                and cad("document.revision") == original_design
            )
            click_control("ui.dock_toggle")
            wait_for(lambda: rpc("ui.state"), lambda v: not v["dock_expanded"], 10)
            click_control("ui.parameter_review_global")
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: v["dock_expanded"] and v["output_tab"] == "parameters",
                10,
            )
            assert rpc("ui.state")["parameter_pending"] == {"width_mm": 80}
            click_control("ui.dock_toggle")
            wait_for(lambda: rpc("ui.state"), lambda v: not v["dock_expanded"], 10)
            click_control("ui.parameter_revert_global")
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: v["parameter_pending"] == {}
                and v["editor_block_reason"] is None,
                10,
            )
            click_control("ui.dock_toggle")
            wait_for(lambda: rpc("ui.state"), lambda v: v["dock_expanded"], 10)
            enter_width()
            click_control("ui.parameter_revert")
            wait_for(
                lambda: rpc("ui.state"), lambda v: v["parameter_pending"] == {}, 10
            )
            enter_width()
            rpc(
                "editor.set_source",
                {
                    "source": "changed",
                    "expected_revision": revision,
                    "replace_dirty": True,
                },
                error=-32000,
            )
            click_control("ui.parameter_apply")
            applied = wait_for(
                lambda: rpc("build.status"),
                lambda v: v["job_id"] == 3 and v["state"] != "running",
                220,
            )
            assert applied["state"] == "success", applied
            assert applied["result"]["operation"] == "parameter_edit"
            assert rpc("editor.get_source") == source_before
            edited_design = cad("document.revision")
            assert edited_design["document_id"] != original_design["document_id"]
            edited_measure = cad(
                "engine.execute", {"command": "inspect.measure", "params": {}}
            )
            assert abs(edited_measure["bodies"][0]["volume_mm3"] - 74 * 77 * 10) < 0.001
            cad(
                "engine.execute",
                {
                    "command": "document.activate",
                    "params": {"document_id": original_design["document_id"]},
                },
            )
            original_after = cad(
                "engine.execute", {"command": "inspect.measure", "params": {}}
            )
            assert abs(original_after["bodies"][0]["volume_mm3"] - 30780) < 0.001
            cad(
                "engine.execute",
                {
                    "command": "document.activate",
                    "params": {"document_id": edited_design["document_id"]},
                },
            )
            assert rpc("ui.state")["parameter_pending"] == {}
            # Apply now exposes progress/output. Explicitly return to Parameters.
            assert rpc("ui.state")["output_tab"] == "output"
            click_stable_control(rpc, focus_editor(), "ui.parameters_tab")
            wait_for(
                lambda: rpc("ui.state"), lambda v: v["output_tab"] == "parameters", 10
            )
            # Discard-and-Run is verified against the unchanged Python input (width 60).
            enter_width(90)
            click_control("build.start")
            wait_for(lambda: rpc("ui.state"), lambda v: v["pending_run_confirm"], 10)
            click_control("ui.pending_run_discard")
            rerun = wait_for(
                lambda: rpc("build.status"),
                lambda v: v["job_id"] == 4 and v["state"] != "running",
                220,
            )
            assert (
                rerun["state"] == "success"
                and rpc("editor.get_source") == source_before
            )
            rerun_design = cad("document.revision")
            assert rerun_design["document_id"] != edited_design["document_id"]
            assert (
                abs(
                    cad("engine.execute", {"command": "inspect.measure", "params": {}})[
                        "bodies"
                    ][0]["volume_mm3"]
                    - 30780
                )
                < 0.001
            )
            cad(
                "engine.execute",
                {
                    "command": "document.activate",
                    "params": {"document_id": edited_design["document_id"]},
                },
            )
            assert (
                abs(
                    cad("engine.execute", {"command": "inspect.measure", "params": {}})[
                        "bodies"
                    ][0]["volume_mm3"]
                    - 56980
                )
                < 0.001
            )
            # The actual document panel reads immutable source runs, never
            # the differently sized live CAD tab or another model's run.
            before_history = cad("document.revision")
            click_control("ui.runs_tab")
            history = wait_for(
                lambda: rpc("ui.state"), lambda v: v["output_tab"] == "runs", 10
            )["run_history"]
            assert [row["run_id"] for row in history["runs"]] == ["run-4", "run-2"], (
                history
            )
            assert history["selected"]["run_id"] == "run-4"
            assert all(row["current_revision"] for row in history["runs"])
            comparison = history["comparison"]
            assert (
                comparison["selected_run_id"] == "run-4"
                and comparison["previous_run_id"] == "run-2"
            ), comparison
            assert comparison["body_count"] == {
                "previous": 1,
                "selected": 1,
                "delta": 0,
            }
            volumes = comparison["volume_mm3"]
            assert (
                abs(volumes["previous"] - 30780) < 0.001
                and abs(volumes["selected"] - 30780) < 0.001
            )
            assert (
                abs(volumes["delta"]) < 0.001
                and cad("document.revision") == before_history
            )
            click_control("ui.run_history_picker")
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: any(
                    c["command"] == "ui.run_history_select.run-2" for c in v["controls"]
                ),
                10,
            )
            click_control("ui.run_history_select.run-2")
            historical = wait_for(
                lambda: rpc("ui.state"),
                lambda v: v["run_history"]["selected"]["run_id"] == "run-2",
                10,
            )["run_history"]["selected"]
            assert historical["current_revision"] and historical["state"] == "succeeded"
            assert rpc("ui.state")["run_history"]["comparison"] is None
            assert historical["measurement"]["state"] == "available"
            assert (
                abs(
                    historical["measurement"]["measurement"]["bodies"][0]["volume_mm3"]
                    - 30780
                )
                < 0.001
            )
            assert any(
                row["name"] == "width_mm" and row["value"] == 60
                for row in historical["parameters"]["parameters"]
            )
            assert (
                cad("document.revision") == before_history
                and rpc("editor.get_source") == source_before
            )
            evidence["document_run_history"] = {
                "selected": historical,
                "live_volume_mm3": 56980,
                "comparison": comparison,
                "other_model_excluded": True,
                "cad_unchanged": True,
                "screenshot": screenshot("native-run-history.png"),
            }
            if rpc("ui.state")["incoming_mcp"] is not None:
                # The live CAD tab has width 80 and volume 56980. Neither retained
                # source run may accidentally observe that live document.
                before_agent = cad("document.revision")
                adapter.with_suffix(".native_runs").write_text(
                    json.dumps(
                        {
                            "runs": ["run-2", "run-4"],
                            "volume_mm3": 30780,
                            "bbox": second_measure["bodies"][0]["bbox"],
                        }
                    ),
                    encoding="utf-8",
                )

                def agent_status():
                    return rpc("ui.state")["incoming_mcp"]

                def agent_click(name):
                    click_stable_control(rpc, focus_editor(), name)

                agent_click("ui.tools_menu")
                agent_click("ui.assistant_dialog")
                wait_for(agent_status, lambda v: v["assistant"]["open"], 15)
                agent_click("ui.assistant_refresh")
                wait_for(agent_status, lambda v: v["assistant"]["scanned"], 15)
                agent_click("ui.assistant_agent.codex")
                agent_click("ui.assistant_connect")
                ready = wait_for(
                    agent_status,
                    lambda v: v["assistant"]["chat"]["phase"] == "Ready",
                    30,
                )
                assert ready["enabled"] and ready["model_mode"]
                proof = json.loads(
                    adapter.with_suffix(".native_runs_done").read_text(encoding="utf-8")
                )
                assert proof == {"verified": True, "runs": ["run-2", "run-4"]}
                assert cad("document.revision") == before_agent
                assert rpc("editor.get_source") == source_before
                agent_click("ui.assistant_disconnect")
                wait_for(
                    agent_status,
                    lambda v: not v["enabled"] and not v["assistant"]["chat"]["active"],
                    30,
                )
                agent_click("ui.assistant_close")
                wait_for(agent_status, lambda v: not v["assistant"]["open"], 15)
                evidence["assistant_native_run_history"] = {
                    "verified": True,
                    "runs": proof["runs"],
                    "historical_volume_mm3": 30780,
                    "live_volume_mm3": 56980,
                    "unrelated_runs_denied": True,
                }
            cad(
                "engine.execute",
                {
                    "command": "document.activate",
                    "params": {"document_id": rerun_design["document_id"]},
                },
            )
            evidence["pending_recovery"] = {
                "cancel_preserved": True,
                "collapsed_revert": True,
                "collapsed_review": True,
                "explicit_editor_block_reason": True,
                "discard_run": True,
                "prior_cad_preserved": True,
            }
            evidence["interactive_parameter_edit"] = {
                "original": original_after,
                "edited": edited_measure,
                "source_preserved": True,
                "reverted_before_apply": True,
            }
            after = cad("document.revision")
            rpc(
                "editor.set_source",
                {
                    "source": "from cbpf import Box\nmodel = Box(0,10,5)\n",
                    "expected_revision": revision,
                    "replace_dirty": True,
                },
            )
            assert rpc("ui.state")["parameters"] is None
            rpc("build.start")
            failed = wait_for(
                lambda: rpc("build.status"), lambda v: v["state"] != "running", 220
            )
            assert failed["state"] == "unknown_or_failed", failed
            assert rpc("connection.status")["host_build"] is None
            assert cad("document.revision") == after, (
                "Invalid source changed the desktop design"
            )
            click_control("ui.runs_tab")
            failed_history = wait_for(
                lambda: rpc("ui.state"), lambda v: v["output_tab"] == "runs", 10
            )["run_history"]
            assert [row["run_id"] for row in failed_history["runs"]] == [
                "run-5",
                "run-4",
                "run-2",
            ]
            assert failed_history["selected"]["run_id"] == "run-5"
            assert failed_history["selected"]["state"] == "unknown_or_failed"
            assert failed_history["selected"]["current_revision"]
            assert failed_history["selected"]["measurement"]["state"] == "unavailable"
            assert failed_history["selected"]["measurement"]["measurement"] is None
            assert failed_history["comparison"]["state"] == "unavailable"
            assert failed_history["comparison"]["previous_run_id"] == "run-4"
            assert failed_history["comparison"]["volume_mm3"] is None
            assert all(
                not row["current_revision"] for row in failed_history["runs"][1:]
            )
            click_control("ui.run_history_picker")
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: any(
                    c["command"] == "ui.run_history_select.run-2" for c in v["controls"]
                ),
                10,
            )
            click_control("ui.run_history_select.run-2")
            older = wait_for(
                lambda: rpc("ui.state"),
                lambda v: v["run_history"]["selected"]["run_id"] == "run-2",
                10,
            )["run_history"]["selected"]
            assert not older["current_revision"]
            assert older["measurement"] == historical["measurement"]
            assert cad("document.revision") == after
            evidence["document_run_history"]["older_revision"] = older
            evidence["document_run_history"]["failed_measurement_unavailable"] = True
            evidence["document_run_history"]["older_screenshot"] = screenshot(
                "native-run-history-older.png"
            )
            cad(
                "engine.execute",
                {
                    "command": "document.activate",
                    "params": {"document_id": initial["document_id"]},
                },
            )
            preserved = cad(
                "engine.execute", {"command": "inspect.measure", "params": {}}
            )
            assert (
                preserved["body_count"] == 1
                and abs(preserved["bodies"][0]["volume_mm3"] - 504) < 0.001
            )
            cad(
                "engine.execute",
                {
                    "command": "document.activate",
                    "params": {"document_id": after["document_id"]},
                },
            )
            evidence.update(
                {
                    "native_build": built,
                    "desktop_measure": measured,
                    "original_measure": preserved,
                    "open_tabs": tabs,
                    "second_run": second,
                    "parameter_snapshot": rows,
                    "invalid_build": failed,
                    "copied_trace": copied_trace,
                    "parameter_screenshot": parameter_screenshot,
                    "second_measure": second_measure,
                    "connection_failure": connect_error,
                    "authentication": "host-generated token file",
                    "observed_host_build": observed,
                    "build_screenshot": screenshot("native-build.png"),
                }
            )
            # Actual Forge/CAD use of the source-visible region checkbox.
            region_model = "from cbpf import Box\nmodel = Box(20,10,5)\n# region Extra cut\nmodel = model - Box(4,4,7)\n# endregion\n"
            disabled_model = region_model.replace(
                "# region Extra cut", "# region [disabled] Extra cut"
            ).replace("model = model - Box(4,4,7)", "#| model = model - Box(4,4,7)")
            rpc(
                "editor.set_source",
                {
                    "source": region_model,
                    "expected_revision": rpc("editor.get_source")["revision"],
                    "replace_dirty": True,
                },
            )
            rpc("connection.connect")
            wait_for(
                lambda: rpc("connection.status"),
                lambda v: v["state"] == "connected",
                30,
            )
            before_region = cad("document.revision")
            before_job = rpc("build.status")["job_id"]
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: any(
                    c["command"] == "ui.region.2" and c.get("checked") is True
                    for c in v["controls"]
                ),
                10,
            )
            click_control("ui.region.2")
            wait_for(
                lambda: rpc("editor.get_source"),
                lambda v: v["source"] == disabled_model,
                10,
            )
            assert cad("document.revision") == before_region
            assert rpc("build.status")["job_id"] == before_job
            click_control("build.start")
            off = wait_for(
                lambda: rpc("build.status"),
                lambda v: v["job_id"] == before_job + 1 and v["state"] != "running",
                220,
            )
            assert off["state"] == "success", off
            off_design = cad("document.revision")
            off_measure = cad(
                "engine.execute", {"command": "inspect.measure", "params": {}}
            )
            assert (
                off_measure["body_count"] == 1
                and abs(off_measure["bodies"][0]["volume_mm3"] - 1000) < 0.001
            ), off_measure
            wait_for(
                lambda: rpc("ui.state"),
                lambda v: any(
                    c["command"] == "ui.region.2" and c.get("checked") is False
                    for c in v["controls"]
                ),
                10,
            )
            click_control("ui.region.2")
            wait_for(
                lambda: rpc("editor.get_source"),
                lambda v: v["source"] == region_model,
                10,
            )
            assert cad("document.revision") == off_design
            assert rpc("build.status")["job_id"] == before_job + 1
            click_control("build.start")
            on = wait_for(
                lambda: rpc("build.status"),
                lambda v: v["job_id"] == before_job + 2 and v["state"] != "running",
                220,
            )
            assert on["state"] == "success", on
            on_design = cad("document.revision")
            assert on_design["document_id"] != off_design["document_id"]
            on_measure = cad(
                "engine.execute", {"command": "inspect.measure", "params": {}}
            )
            assert (
                on_measure["body_count"] == 1
                and abs(on_measure["bodies"][0]["volume_mm3"] - 920) < 0.001
            ), on_measure
            for doc, volume in [(off_design, 1000), (initial, 504)]:
                cad(
                    "engine.execute",
                    {
                        "command": "document.activate",
                        "params": {"document_id": doc["document_id"]},
                    },
                )
                measured_again = cad(
                    "engine.execute", {"command": "inspect.measure", "params": {}}
                )
                assert (
                    measured_again["body_count"] == 1
                    and abs(measured_again["bodies"][0]["volume_mm3"] - volume) < 0.001
                )
            cad(
                "engine.execute",
                {
                    "command": "document.activate",
                    "params": {"document_id": on_design["document_id"]},
                },
            )
            evidence["native_region"] = {
                "disabled": off_measure,
                "enabled": on_measure,
                "no_automatic_build": True,
                "previous_documents_preserved": True,
            }
            # Isolated disposable native document: observe the host's direct
            # expression semantics before wiring a live Remote edit to it.
            from .live_parameter_probe import qualify as qualify_live_parameters

            probe_source = fixture.read_text(encoding="utf-8")
            rpc(
                "editor.set_source",
                {
                    "source": probe_source,
                    "expected_revision": rpc("editor.get_source")["revision"],
                    "replace_dirty": True,
                },
            )
            job = rpc("build.start")
            probe_build = wait_for(
                lambda: rpc("build.status"),
                lambda v: v["job_id"] == job["job_id"] and v["state"] != "running",
                220,
            )
            assert probe_build["state"] == "success", probe_build
            click_control("ui.parameters_tab")
            wait_for(
                lambda: rpc("ui.state"), lambda v: v["output_tab"] == "parameters", 10
            )
            before_refresh = cad("document.revision")
            click_control("ui.parameter_refresh")
            wait_for(
                lambda: rpc("connection.status"),
                lambda v: v["state"] == "connected",
                30,
            )
            assert rpc("ui.state")["parameter_pending"] == {}
            assert cad("document.revision") == before_refresh

            def refresh_formula(formula):
                click_control("ui.parameter_refresh")
                current = wait_for(
                    lambda: rpc("ui.state"),
                    lambda v: v["parameter_pending"] is None
                    and v["parameter_table"] is not None
                    and any(
                        r["name"] == "wall_mm" and r["display_value"] == 8
                        for r in v["parameter_table"]
                    ),
                    30,
                )
                assert {r["name"]: r for r in current["parameter_table"]} == formula[
                    "rows"
                ]
                assert rpc("connection.status")["document"] == {
                    "document_id": formula["binding"]["document_id"],
                    "revision": str(formula["binding"]["revision"]),
                }
                assert cad("document.revision") == formula["binding"]
                assert not any(
                    c["command"] == "ui.parameter.width_mm" and c["enabled"]
                    for c in current["controls"]
                )
                assert rpc("build.status")["job_id"] == probe_build["job_id"]

            evidence["live_parameter_host"] = qualify_live_parameters(
                cad, refresh_formula
            )
            # Direct host edits must not change the Python editor or unrelated tabs.
            assert rpc("editor.get_source")["source"] == probe_source
            current = cad("document.revision")
            cad(
                "engine.execute",
                {
                    "command": "document.activate",
                    "params": {"document_id": initial["document_id"]},
                },
            )
            sentinel_again = cad(
                "engine.execute", {"command": "inspect.measure", "params": {}}
            )
            assert abs(sentinel_again["bodies"][0]["volume_mm3"] - 504) < 0.001
            sentinel_revision = cad("document.revision")
            click_control("ui.parameter_refresh")
            wait_for(
                lambda: rpc("connection.status"),
                lambda v: v["state"] == "disconnected",
                30,
            )
            assert rpc("ui.state")["parameter_table"] is None
            assert cad("document.revision") == sentinel_revision
            evidence["parameter_refresh"] = {
                "same_revision_snapshot_retained": True,
                "external_formula_read": True,
                "stale_edit_invalidated": True,
                "wrong_active_document_rejected": True,
                "no_mutation": True,
            }
            cad(
                "engine.execute",
                {
                    "command": "document.activate",
                    "params": {"document_id": current["document_id"]},
                },
            )
            # The disposable host also exercises document-scoped MCP without
            # launching another SolidCraft desktop or saving/opening a model.
            from .desktop_transaction_probe import qualify as qualify_transaction

            cad(
                "engine.execute",
                {
                    "command": "document.activate",
                    "params": {"document_id": initial["document_id"]},
                },
            )
            evidence["desktop_transaction"] = qualify_transaction(
                cli, cad_port, source_workspace, env, cad
            )
            cad(
                "engine.execute",
                {
                    "command": "document.activate",
                    "params": {"document_id": current["document_id"]},
                },
            )
            Path("native-worker-evidence.json").write_text(
                json.dumps(evidence, indent=2), encoding="utf-8"
            )
        # Exercise the actual native close event, not an RPC shutdown shortcut.
        current = rpc("editor.get_source")
        if not current["dirty"]:
            rpc(
                "editor.set_source",
                {
                    "source": current["source"] + "\\n# unsaved close probe",
                    "expected_revision": current["revision"],
                    "replace_dirty": True,
                },
            )
        original = rpc("editor.get_source")
        if not native_host:
            # Force an actual local save failure without permissions assumptions:
            # an existing source file is temporarily replaced by a directory.
            target = source_workspace / "model.py"
            backup = source_workspace / "model.py.backup"
            target.rename(backup)
            target.mkdir()
            try:
                request_close(focus_editor())
                wait_for(
                    lambda: rpc("ui.state"),
                    lambda v: v["close_prompt"]
                    and any(c["command"] == "ui.close_save" for c in v["controls"]),
                    10,
                )
                click_control("ui.close_save")
                wait_for(
                    lambda: rpc("ui.state"),
                    lambda v: v["close_prompt"] and bool(v["close_error"]),
                    10,
                )
                assert process.poll() is None
                assert rpc("editor.get_source") == original
                click_control("ui.close_cancel")
                wait_for(lambda: rpc("ui.state"), lambda v: not v["close_prompt"], 10)
            finally:
                target.rmdir()
                backup.rename(target)
            evidence["failed_save_close"] = {
                "unsaved_source_preserved": True,
                "process_remained_open": True,
            }
        request_close(focus_editor())
        wait_for(lambda: rpc("ui.state"), lambda v: v["close_prompt"], 10)
        click_control("ui.close_cancel")
        wait_for(lambda: rpc("ui.state"), lambda v: not v["close_prompt"], 10)
        assert rpc("editor.get_source") == original
        request_close(focus_editor())
        wait_for(lambda: rpc("ui.state"), lambda v: v["close_prompt"], 10)
        click_control("ui.close_discard")
        assert process.wait(timeout=15) == 0
        # A fresh clean editor must close without confirmation.
        clean = subprocess.Popen(
            [sys.argv[1]], env=dict(env, FORGE_REMOTE_CONTROL_TOKEN="")
        )
        try:

            def clean_window():
                result = subprocess.run(
                    [
                        "xdotool",
                        "search",
                        "--onlyvisible",
                        "--pid",
                        str(clean.pid),
                        "--name",
                        "^Forge CAD Remote ",
                    ],
                    capture_output=True,
                    text=True,
                )
                return result.stdout.splitlines()

            windows = wait_for(clean_window, bool, 30)
            request_close(windows[0])
            assert clean.wait(timeout=15) == 0
        finally:
            if clean.poll() is None:
                clean.terminate()
                clean.wait(timeout=10)
        evidence["native_close"] = {
            "cancel_preserved_source": True,
            "discard_exited": True,
            "clean_exited": True,
        }
        Path("native-control.json").write_text(
            json.dumps(evidence, indent=2), encoding="utf-8"
        )
        print(json.dumps(evidence, indent=2))
    finally:
        if process.poll() is None:
            process.terminate()
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
        if host is not None:
            host.terminate()
            try:
                host.wait(timeout=10)
            except subprocess.TimeoutExpired:
                host.kill()
                host.wait()
        workspace.cleanup()


if __name__ == "__main__":
    main()
