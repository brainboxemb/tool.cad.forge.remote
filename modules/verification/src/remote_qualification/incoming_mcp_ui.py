"""Actual local GUI grant and independent HTTP client; never record credentials."""

import base64
import json
import os
import queue
import secrets
import socket
import subprocess
import sys
import tempfile
import threading
import time
from http.client import HTTPConnection
from pathlib import Path
from urllib.parse import urlparse

from .incoming_mcp_http import qualify as qualify_http_parser
from .paths import FIXTURES
from .x11_close import request_close
from .x11_controls import click_control as click_stable_control

META = {
    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
    "io.modelcontextprotocol/clientInfo": {"name": "desktop-test", "version": "1"},
    "io.modelcontextprotocol/clientCapabilities": {},
}


def assistant_observation(state: dict, target: str | None) -> dict:
    """Bounded fixture state, never source, messages, credentials or raw RPC."""

    def pointer(value):
        if value is None:
            return None
        return {
            key: value.get(key)
            for key in ("pointer_down", "pointer_pos", "pixels_per_point")
        }

    names = {target, "ui.assistant_kind.endpoint", "ui.assistant_add_save"}
    controls = []
    for row in state["controls"]:
        if row["command"] not in names:
            continue
        controls.append(
            {
                "command": row["command"],
                "enabled": row["enabled"],
                "hovered": row.get("hovered"),
                "viewport": row.get("viewport"),
                "rect": {
                    key: row["rect"][key] for key in ("x", "y", "width", "height")
                },
            }
        )
        if len(controls) == 8:
            break
    incoming = state["incoming_mcp"]
    assistant = incoming["assistant"]
    return {
        "target": target,
        "frame": state["frame"],
        "root_input": pointer(state),
        "native_input": pointer(state.get("assistant_native_input")),
        "controls": controls,
        "assistant": {
            key: assistant.get(key)
            for key in ("open", "docked", "add_open", "scanning", "profile_count")
        },
        "dialog_open": incoming.get("dialog_open"),
        "enabled": incoming.get("enabled"),
    }


def main() -> None:
    """Qualify actual MCP interactions with the desktop application."""
    token = secrets.token_hex(32)
    fake = tempfile.TemporaryDirectory()
    adapter = Path(fake.name) / "codex-acp"
    peer = FIXTURES / "acp_chat_peer.py"
    adapter.write_text(
        f"#!{sys.executable}\n" + peer.read_text(encoding="utf-8"), encoding="utf-8"
    )
    adapter.chmod(0o700)
    from .reference_expectations import write_reference_expectations

    write_reference_expectations(adapter.parent)
    worker_identity = json.loads(
        subprocess.check_output(
            [sys.argv[1], "--validation-identity-json"], encoding="utf-8", timeout=15
        )
    )
    if worker_identity is not None:
        adapter.with_suffix(".validation_enabled").touch()
    copilot = Path(fake.name) / "copilot"
    copilot.write_bytes(adapter.read_bytes())
    copilot.chmod(0o700)
    process = subprocess.Popen(
        [sys.argv[1]],
        env=dict(
            os.environ,
            FORGE_REMOTE_CONTROL_TOKEN=token,
            PATH=fake.name + os.pathsep + os.environ.get("PATH", ""),
        ),
        stdout=subprocess.PIPE,
        text=True,
        bufsize=1,
    )
    lines = queue.Queue()

    def read():
        for line in process.stdout:
            lines.put(line)
        lines.put(None)

    threading.Thread(target=read, daemon=True).start()
    evidence = {"result": "failed", "cases": []}
    rpc = None
    last_click = None
    try:
        until = time.monotonic() + 60
        while True:
            line = lines.get(timeout=max(0.1, until - time.monotonic()))
            if line is None:
                raise RuntimeError("Editor exited before startup")
            if line.startswith("FORGE_REMOTE_CONTROL_PORT="):
                control = int(line.partition("=")[2])
                break

        def rpc(method, params=None):
            with socket.create_connection(("127.0.0.1", control), timeout=10) as sock:
                sock.sendall(
                    json.dumps(
                        {
                            "jsonrpc": "2.0",
                            "id": 1,
                            "method": method,
                            "params": params or {},
                            "token": token,
                        }
                    ).encode()
                    + b"\n"
                )
                with sock.makefile("rb") as stream:
                    response = json.loads(stream.readline(9 * 1024 * 1024))
            assert "error" not in response, (method, response.get("error"))
            return response["result"]

        def wait(action, predicate, seconds=15):
            deadline = time.monotonic() + seconds
            while time.monotonic() < deadline:
                value = action()
                if predicate(value):
                    return value
                time.sleep(0.1)
            raise TimeoutError("Expected UI/endpoint state not reached")

        def focus(native=False):
            # X11 QueryTree can race a disappearing clipboard window. Retry only
            # discovery/focus, never an actual click or its expected state.
            deadline = time.monotonic() + 5
            last = None
            while time.monotonic() < deadline and process.poll() is None:
                try:
                    windows = subprocess.check_output(
                        [
                            "xdotool",
                            "search",
                            "--all",
                            "--onlyvisible",
                            "--pid",
                            str(process.pid),
                            "--name",
                            "^ForgeScript Assistant$"
                            if native
                            else "^Forge CAD Remote ",
                        ],
                        text=True,
                        timeout=2,
                        stderr=subprocess.PIPE,
                    ).splitlines()
                    if windows:
                        window = windows[0]
                        subprocess.run(
                            ["xdotool", "windowraise", window, "windowfocus", window],
                            check=True,
                            timeout=2,
                            stderr=subprocess.PIPE,
                        )
                        return window
                except subprocess.SubprocessError as error:
                    last = error
                time.sleep(0.1)
            raise RuntimeError("Could not focus Forge CAD Remote window") from last

        def click(name):
            nonlocal last_click
            last_click = name
            # Controls in a native viewport use that window's local coordinates.
            target = wait(
                lambda: next(
                    (
                        c
                        for c in rpc("ui.state")["controls"]
                        if c["command"] == name and c["enabled"]
                    ),
                    None,
                ),
                bool,
            )
            native = target.get("viewport") == "assistant-native"
            click_stable_control(rpc, focus(native), name, native=native)

        def status():
            return rpc("ui.state")["incoming_mcp"]

        def dialog():
            if not status()["dialog_open"]:
                click("ui.tools_menu")
                click("ui.mcp_dialog")
            wait(status, lambda v: v["dialog_open"])

        def clipboard():
            try:
                raw = subprocess.check_output(
                    ["xclip", "-selection", "clipboard", "-o"],
                    text=True,
                    timeout=3,
                    stderr=subprocess.DEVNULL,
                )
                value = json.loads(raw)
                if isinstance(value, dict) and "url" in value and "headers" in value:
                    return value
            except (subprocess.SubprocessError, ValueError):
                pass
            return {}

        def enable(share=False, proposal=False):
            wait(status, lambda v: v["lifecycle"] == "off")
            dialog()
            if share:
                click("ui.mcp_share")
            if proposal:
                assert share
                click("ui.mcp_proposal")
            click("ui.mcp_enable")
            wait(
                status,
                lambda v: v["enabled"]
                and v["sharing_source"] == share
                and v["proposal_mode"] == proposal,
            )
            # Clear stale clipboard before deliberately copying the fresh credential.
            subprocess.run(
                ["xclip", "-selection", "clipboard", "-i"],
                input="pending",
                text=True,
                check=True,
            )
            click("ui.mcp_copy")
            info = wait(clipboard, lambda v: bool(v))
            url = urlparse(info["url"])
            auth = info["headers"]["Authorization"]
            assert (
                url.scheme == "http"
                and url.hostname == "127.0.0.1"
                and url.path == "/mcp"
            )
            assert auth.startswith("Bearer ") and len(auth) == 71

            def copied_text(control, predicate):
                subprocess.run(
                    ["xclip", "-selection", "clipboard", "-i"],
                    input="pending",
                    text=True,
                    check=True,
                )
                click(control)

                def read():
                    try:
                        return subprocess.check_output(
                            ["xclip", "-selection", "clipboard", "-o"],
                            text=True,
                            timeout=3,
                            stderr=subprocess.DEVNULL,
                        )
                    except subprocess.SubprocessError:
                        return ""

                return wait(read, predicate)

            if not share and not proposal:
                codex = copied_text(
                    "ui.mcp_copy_codex",
                    lambda v: v.startswith("[mcp_servers.forge_remote]"),
                )
                assert (
                    codex
                    == '[mcp_servers.forge_remote]\nurl = "'
                    + info["url"]
                    + '"\nbearer_token_env_var = "FORGE_REMOTE_MCP_TOKEN"\n'
                )
                claude = copied_text(
                    "ui.mcp_copy_claude", lambda v: '"mcpServers"' in v
                )
                assert json.loads(claude) == {
                    "mcpServers": {
                        "forge_remote": {
                            "type": "http",
                            "url": info["url"],
                            "headers": {
                                "Authorization": "Bearer ${FORGE_REMOTE_MCP_TOKEN}"
                            },
                        }
                    }
                }
                assert auth[7:] not in codex and auth[7:] not in claude
                credential = copied_text("ui.mcp_copy_token", lambda v: v == auth[7:])
                assert credential == auth[7:]
                # Remove the credential from clipboard; never include it in evidence.
                subprocess.run(
                    ["xclip", "-selection", "clipboard", "-i"],
                    input="cleared",
                    text=True,
                    check=True,
                )

            assert auth not in json.dumps(rpc("ui.state"))
            return url.port, auth

        def http(endpoint, body, *, extra=None, auth=True, expected=200, path="/mcp"):
            port, credential = endpoint
            headers = {
                "Accept": "application/json, text/event-stream",
                "Content-Type": "application/json",
            }
            if auth is True:
                headers["Authorization"] = credential
            elif isinstance(auth, str):
                headers["Authorization"] = auth
            headers.update(extra or {})
            connection = HTTPConnection("127.0.0.1", port, timeout=12)
            try:
                payload = body if isinstance(body, bytes) else json.dumps(body).encode()
                connection.request("POST", path, body=payload, headers=headers)
                response = connection.getresponse()
                raw = response.read(2 * 1024 * 1024 + 1)
                assert response.status in (
                    [expected] if isinstance(expected, int) else expected
                ), response.status
                assert len(raw) <= 2 * 1024 * 1024
                return (
                    json.loads(raw)
                    if raw
                    and response.getheader("content-type", "").startswith(
                        "application/json"
                    )
                    else None
                )
            finally:
                connection.close()

        def message(method, params):
            return {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}

        def modern(endpoint, method, params=None, tool=None, expected=200):
            headers = {"MCP-Protocol-Version": "2026-07-28", "Mcp-Method": method}
            if tool:
                headers["Mcp-Name"] = tool
            return http(
                endpoint,
                message(method, {"_meta": META, **(params or {})}),
                extra=headers,
                expected=expected,
            )

        def call(endpoint, name, args=None):
            response = modern(
                endpoint, "tools/call", {"name": name, "arguments": args or {}}, name
            )
            return json.loads(response["result"]["content"][0]["text"])

        def tools(endpoint):
            return {
                x["name"] for x in modern(endpoint, "tools/list")["result"]["tools"]
            }

        def closed(endpoint):
            try:
                with socket.create_connection(("127.0.0.1", endpoint[0]), timeout=0.2):
                    return False
            except OSError:
                return True

        def screenshot(name):
            focus()
            ticket = rpc("ui.screenshot")
            result = wait(
                lambda: rpc(
                    "ui.screenshot_status", {"capture_id": ticket["capture_id"]}
                ),
                lambda v: v["state"] != "running",
                25,
            )
            assert result["state"] == "success", result["state"]
            image = result["image"]
            data = base64.b64decode(image["base64"], validate=True)
            assert (
                data[:8] == b"\x89PNG\r\n\x1a\n"
                and image["width"] > 100
                and image["height"] > 100
            )
            path = Path("build") / f"assistant-{name}.png"
            path.parent.mkdir(exist_ok=True)
            path.write_bytes(data)
            evidence.setdefault("assistant_screenshots", {})[name] = {
                "file": str(path),
                "width": image["width"],
                "height": image["height"],
            }

        def case(name):
            evidence["cases"].append(name)
            print("Incoming MCP UI verified:", name, flush=True)

        assert not status()["enabled"]
        initial_assistant = status()["assistant"]
        assert {k: v for k, v in initial_assistant.items() if k != "chat"} == {
            "open": False,
            "docked": True,
            "scanning": False,
            "scanned": False,
            "failed": False,
            "candidates": [],
            "selected": None,
            "profile_count": 0,
            "add_open": False,
            "connect_available": False,
        }
        assert (
            initial_assistant["chat"]["phase"] == "Disconnected"
            and not initial_assistant["chat"]["active"]
        )
        click("ui.tools_menu")
        click("ui.assistant_dialog")
        wait(status, lambda v: v["assistant"]["open"] and v["assistant"]["docked"])
        assert not status()["assistant"]["scanned"]
        click("ui.assistant_refresh")
        discovered = wait(status, lambda v: v["assistant"]["scanned"])["assistant"]
        assert not discovered["failed"] and not discovered["scanning"]
        rows = discovered["candidates"]
        assert {r["id"] for r in rows} == {"claude", "codex", "opencode", "copilot"}
        assert next(r for r in rows if r["id"] == "codex")["found"]
        assert all(set(r) == {"id", "name", "found"} for r in rows)
        assert fake.name not in json.dumps(discovered) and not status()["enabled"]
        assert not adapter.with_suffix(".launched").exists()
        assert next(r for r in rows if r["id"] == "copilot")["found"]
        click("ui.assistant_agent.copilot")
        wait(status, lambda v: v["assistant"]["selected"] == "copilot")
        click("ui.assistant_agent.codex")
        wait(status, lambda v: v["assistant"]["selected"] == "codex")
        click("ui.assistant_add")
        wait(status, lambda v: v["assistant"]["add_open"])
        click("ui.assistant_add_save")
        wait(
            status,
            lambda v: v["assistant"]["profile_count"] == 1
            and not v["assistant"]["add_open"],
        )
        assert status()["assistant"]["selected"] == "profile:1"
        click("ui.assistant_add")
        wait(status, lambda v: v["assistant"]["add_open"])
        before_endpoint = rpc("ui.state")["frame"]
        click("ui.assistant_kind.endpoint")

        def endpoint_form_disabled(state):
            controls = [
                c for c in state["controls"] if c["command"] == "ui.assistant_add_save"
            ]
            return (
                state["frame"] > before_endpoint
                and len(controls) == 1
                and controls[0]["enabled"] is False
            )

        wait(lambda: rpc("ui.state"), endpoint_form_disabled)
        click("ui.assistant_add_cancel")
        wait(status, lambda v: not v["assistant"]["add_open"])
        click("ui.assistant_remove.1")
        wait(status, lambda v: v["assistant"]["profile_count"] == 0)
        assert not status()["enabled"] and not adapter.with_suffix(".launched").exists()
        assert not copilot.with_suffix(".launched").exists()
        assert fake.name not in json.dumps(status()["assistant"])
        screenshot("disconnected")
        case("assistant-picker-profile-no-launch")

        # Actual local clicks only: default application directory, then explicit override.
        def type_control(name, text):
            click(name)
            subprocess.run(["xdotool", "key", "ctrl+a"], check=True)
            subprocess.run(["xdotool", "type", "--", text], check=True)

        click("ui.assistant_agent.codex")
        expected_cwd = adapter.with_suffix(".expected_cwd")
        expected_cwd.write_text(
            str(Path(sys.argv[1]).resolve().parent), encoding="utf-8"
        )
        wait(status, lambda v: v["assistant"]["connect_available"])
        assert not adapter.with_suffix(".launched").exists()
        click("ui.assistant_advanced")
        click("ui.assistant_chat_only")
        ready = wait(status, lambda v: v["assistant"]["chat"]["phase"] == "Ready")
        assert ready["assistant"]["chat"]["config_count"] == 1 and not ready["enabled"]
        assert ready["assistant_tools"] == "off"
        screenshot("connected-chat-only")
        assert (
            adapter.with_suffix(".launched").exists()
            and not copilot.with_suffix(".launched").exists()
        )
        pids = json.loads(adapter.with_suffix(".launched").read_text(encoding="utf-8"))
        click("ui.assistant_config.0")
        click("ui.assistant_choice.0.1")
        wait(status, lambda v: v["assistant"]["chat"]["config_status"] == "Confirmed")
        type_control("ui.assistant_prompt", "first turn")
        click("ui.assistant_send")
        try:
            streamed = wait(
                status,
                lambda v: v["assistant"]["chat"]["phase"] == "Prompting"
                and v["assistant"]["chat"]["event_count"] > 0,
            )
        except TimeoutError:
            print("Assistant stream state:", status()["assistant"]["chat"], flush=True)
            raise
        layout = {c["command"]: c["rect"] for c in rpc("ui.state")["controls"]}
        conversation = layout["ui.assistant_conversation"]
        prompt = layout["ui.assistant_prompt"]
        assert (
            conversation["height"] > 40
            and conversation["y"] + conversation["height"] <= prompt["y"] + 3
        ), layout
        screenshot("streaming")
        case("assistant-conversation-above-fixed-composer")
        assert (
            streamed["assistant"]["chat"]["turn_count"] == 1 and not streamed["enabled"]
        )
        first_done = wait(status, lambda v: v["assistant"]["chat"]["phase"] == "Ready")
        assert first_done["assistant"]["chat"]["event_count"] == 3
        screenshot("completed")
        # Resize the actual host window; the dialog must keep its composer
        # separate from its conversation even under reduced available space.
        window = focus()
        original = subprocess.check_output(
            ["xdotool", "getwindowgeometry", "--shell", window], text=True
        )
        size = dict(line.split("=", 1) for line in original.splitlines() if "=" in line)
        subprocess.run(["xdotool", "windowsize", window, "800", "600"], check=True)

        def separated():
            layout = {c["command"]: c["rect"] for c in rpc("ui.state")["controls"]}
            conversation = layout.get("ui.assistant_conversation", {})
            prompt = layout.get("ui.assistant_prompt", {})
            return (
                conversation.get("height", 0) > 30
                and conversation["y"] + conversation["height"]
                <= prompt.get("y", -1) + 3
            )

        wait(separated, bool)
        screenshot("reduced-host")
        subprocess.run(
            ["xdotool", "windowsize", window, size["WIDTH"], size["HEIGHT"]], check=True
        )
        case("assistant-reduced-host-keeps-composer")
        before_move = rpc("editor.get_source")
        before_tabs = rpc("editor.tabs")
        before_chat = status()["assistant"]["chat"]

        def separate_columns():
            rows = {c["command"]: c["rect"] for c in rpc("ui.state")["controls"]}
            source = rows.get("ui.editor_validation_status")
            grip = rows.get("ui.dock_grip")
            assistant = rows.get("ui.assistant_conversation")
            return bool(
                source
                and grip
                and assistant
                and source["x"] + source["width"] <= assistant["x"] + 3
                and grip["x"] + grip["width"] <= assistant["x"] + 3
            )

        wait(separate_columns, bool)
        screenshot("assistant-docked")
        document_window = focus()
        click("ui.assistant_dock_toggle")
        native = wait(status, lambda v: not v["assistant"]["docked"])
        assert native["assistant"]["chat"]["phase"] == "Ready"
        assert native["assistant"]["chat"]["turn_count"] == before_chat["turn_count"]
        assert (
            rpc("editor.get_source") == before_move
            and rpc("editor.tabs") == before_tabs
        )
        assert focus(native=True) != document_window
        case("assistant-document-separate-columns")
        type_control("ui.assistant_prompt", "second turn")
        click("ui.assistant_send")
        wait(
            status,
            lambda v: v["assistant"]["chat"]["phase"] == "Prompting"
            and v["assistant"]["chat"]["event_count"] >= 2,
        )
        click("ui.assistant_stop")
        try:
            done = wait(
                status,
                lambda v: v["assistant"]["chat"]["phase"] == "Ready"
                and v["assistant"]["chat"]["turn_count"] == 2,
            )
        except TimeoutError:
            # Only counts/phase/ack metadata; never provider text or credentials.
            print(
                "Assistant cancellation state:",
                status()["assistant"]["chat"],
                flush=True,
            )
            raise
        assert done["assistant"]["chat"]["event_count"] == 3 and not done["enabled"]
        click("ui.assistant_dock_toggle")
        docked = wait(status, lambda v: v["assistant"]["docked"])
        assert docked["assistant"]["chat"]["phase"] == "Ready"
        assert docked["assistant"]["chat"]["turn_count"] == 2
        assert (
            rpc("editor.get_source") == before_move
            and rpc("editor.tabs") == before_tabs
        )
        wait(separate_columns, bool)
        screenshot("assistant-redocked")
        case("assistant-editor-dock-undock-preserve-state")
        case("assistant-native-connected-turn-cancel-redock")
        wait(lambda: adapter.with_suffix(".complete").exists(), bool)
        # No model names, messages, paths or inherited credentials in control state.
        control_state = json.dumps(rpc("ui.state"))
        assert all(
            secret not in control_state
            for secret in (
                fake.name,
                "first turn",
                "second turn",
                "First response",
                token,
            )
        )
        click("ui.assistant_disconnect")
        wait(
            status,
            lambda v: not v["assistant"]["chat"]["active"]
            and v["assistant"]["chat"]["phase"] == "Disconnected",
        )

        def not_live(pid):
            try:
                fields = (
                    Path(f"/proc/{pid}/stat").read_text().rsplit(") ", 1)[1].split()
                )
                return fields[0] in ("Z", "X")
            except FileNotFoundError:
                return True

        wait(lambda: all(not_live(pid) for pid in pids.values()), bool)
        assert not Path(f"/proc/{pids['pid']}").exists()
        case("assistant-connect-two-turns-stream-config-cancel-cleanup")
        case("assistant-connect-without-working-directory")
        expected_cwd.unlink()
        if not any(
            c["command"] == "ui.assistant_directory"
            for c in rpc("ui.state")["controls"]
        ):
            click("ui.assistant_advanced")
        type_control("ui.assistant_directory", fake.name)
        click("ui.assistant_close")
        wait(status, lambda v: not v["assistant"]["open"])
        case("assistant-local-discovery-no-grant")
        source = "# shared café\nfrom cbpf import Box\n# region Model\nmodel = Box(20,10,5)\n# endregion\n"
        rpc(
            "editor.set_source",
            {"source": "# private tab", "expected_revision": 0, "replace_dirty": False},
        )
        private = rpc("editor.tabs")["active"]
        rpc("editor.new")
        current = rpc("editor.get_source")
        rpc(
            "editor.set_source",
            {
                "source": source,
                "expected_revision": current["revision"],
                "replace_dirty": False,
            },
        )
        binding = {
            "tab_id": rpc("editor.tabs")["active"],
            "revision": rpc("editor.get_source")["revision"],
        }

        # Reuse the same Assistant and existing MCP listener, with explicit opt-in.
        def share_assistant():
            marker = adapter.with_suffix(".mcp")
            marker.unlink(missing_ok=True)
            click("ui.tools_menu")
            click("ui.assistant_dialog")
            wait(status, lambda v: v["assistant"]["open"])
            # Alternative read-only connection lives under Advanced.
            if not any(
                c["command"] == "ui.assistant_share_source"
                for c in rpc("ui.state")["controls"]
            ):
                click("ui.assistant_advanced")
            click("ui.assistant_share_source")
            ready = wait(
                status, lambda v: v["assistant"]["chat"]["phase"] == "Ready", 30
            )
            assert (
                ready["enabled"]
                and ready["assistant_grant"]
                and ready["sharing_source"]
            )
            assert ready["granted_binding"] == binding and not ready["proposal_mode"]
            proof = json.loads(marker.read_text(encoding="utf-8"))
            assert proof["verified"] is True
            return proof["port"], None

        assistant_endpoint = share_assistant()
        assert any(
            a["operation"] == "editor_read" and a["outcome"] == "Completed on owner"
            for a in status()["activity"]
        )
        rpc("editor.select_tab", {"id": private})
        wait(status, lambda v: not v["enabled"] and not v["assistant_grant"])
        wait(lambda: closed(assistant_endpoint), bool)
        click("ui.assistant_disconnect")
        wait(status, lambda v: not v["assistant"]["chat"]["active"])
        click("ui.assistant_close")
        wait(status, lambda v: not v["assistant"]["open"])
        rpc("editor.select_tab", {"id": binding["tab_id"]})
        # Tab switching advances the owner revision even when source text is unchanged.
        assert rpc("editor.get_source")["source"] == source
        binding = {
            "tab_id": rpc("editor.tabs")["active"],
            "revision": rpc("editor.get_source")["revision"],
        }
        case("assistant-mcp-source-grant-tab-revoke")
        assistant_endpoint = share_assistant()
        click("ui.assistant_disconnect")
        wait(status, lambda v: not v["enabled"] and not v["assistant_grant"])
        wait(lambda: closed(assistant_endpoint), bool)
        wait(status, lambda v: not v["assistant"]["chat"]["active"])
        click("ui.assistant_close")
        wait(status, lambda v: not v["assistant"]["open"])
        case("assistant-mcp-disconnect-revokes")
        first = enable()
        assert "result" in modern(first, "server/discover")
        assert tools(first) == {"app_info", "connection_status", "editor_tabs"}
        assert call(first, "editor_tabs") == {"active": None, "tabs": []}
        assert "instance" not in call(first, "app_info")
        assert "port" not in call(first, "connection_status")
        activity = wait(
            status,
            lambda v: any(
                a["operation"] == "app_info" and a["outcome"] == "Completed on owner"
                for a in v["activity"]
            ),
        )
        assert activity["granted_binding"] is None
        assert all(
            set(a) == {"sequence", "operation", "outcome"} for a in activity["activity"]
        )
        assert activity["activity_count"] <= 64
        click("ui.mcp_clear_activity")
        wait(status, lambda v: v["activity_count"] == 0)
        case("agent-activity-and-clear")
        case("metadata-only")
        init = message(
            "initialize",
            {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "legacy", "version": "1"},
            },
        )
        assert http(first, init)["result"]["protocolVersion"] == "2025-11-25"
        legacy = {"MCP-Protocol-Version": "2025-11-25"}
        http(
            first,
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            extra=legacy,
            expected=202,
        )
        assert (
            len(http(first, message("tools/list", {}), extra=legacy)["result"]["tools"])
            == 3
        )
        assert "result" in http(
            first,
            message("tools/call", {"name": "app_info", "arguments": {}}),
            extra=legacy,
        )
        case("legacy-protocol")
        for name, extra, auth, expected in [
            ("missing-auth", {}, False, 401),
            ("wrong-auth", {}, "Bearer " + "00" * 32, 401),
            ("origin", {"Origin": "http://127.0.0.1"}, True, 403),
            ("host", {"Host": "example.test"}, True, 403),
            ("forwarded", {"Forwarded": "for=127.0.0.1"}, True, 400),
        ]:
            http(first, init, extra=extra, auth=auth, expected=expected)
            case(name)
        http(first, b"x" * 65537, expected=413)
        case("oversize")
        http(first, b"{", expected=400)
        case("malformed")
        denied = modern(
            first, "tools/call", {"name": "run_model", "arguments": {}}, "run_model"
        )
        assert "error" in denied or denied.get("result", {}).get("isError") is True
        case("unknown-tool")
        qualify_http_parser(first, case)
        click("ui.mcp_close")
        wait(status, lambda v: not v["dialog_open"])
        assert "app_info" in tools(first)
        dialog()
        click("ui.mcp_stop")
        wait(status, lambda v: not v["enabled"])
        wait(lambda: closed(first), bool)
        case("stop-closes-endpoint")
        second = enable(True)
        assert first[1] != second[1]
        http(second, init, auth=first[1], expected=401)
        assert tools(second) == {
            "app_info",
            "connection_status",
            "editor_tabs",
            "editor_read",
        }
        tabs = call(second, "editor_tabs")
        assert len(tabs["tabs"]) == 1 and tabs["active"] == binding["tab_id"]
        observed = call(second, "editor_read", binding)
        assert (
            observed["source"] == source and observed["revision"] == binding["revision"]
        )
        denied = modern(
            second,
            "tools/call",
            {
                "name": "editor_read",
                "arguments": {"tab_id": private, "revision": binding["revision"]},
            },
            "editor_read",
        )
        assert "error" in denied or denied.get("result", {}).get("isError") is True
        agent = wait(
            status,
            lambda v: any(
                a["operation"] == "editor_read" and a["outcome"] == "Rejected"
                for a in v["activity"]
            ),
        )
        assert agent["granted_binding"] == binding
        assert any(
            a["operation"] == "editor_read" and a["outcome"] == "Completed on owner"
            for a in agent["activity"]
        )
        serialized = json.dumps(agent["activity"])
        assert source not in serialized and second[1] not in serialized
        case("agent-activity-source-grant")
        case("exact-source-grant")
        # Actual rendered dialog, with endpoint but no displayed credential.
        focus()
        ticket = rpc("ui.screenshot")
        image = wait(
            lambda: rpc("ui.screenshot_status", {"capture_id": ticket["capture_id"]}),
            lambda v: v["state"] != "running",
            25,
        )
        assert image["state"] == "success"
        Path("native-incoming-mcp.png").write_bytes(
            base64.b64decode(image["image"]["base64"], validate=True)
        )
        rpc(
            "editor.set_source",
            {
                "source": source + "# changed",
                "expected_revision": binding["revision"],
                "replace_dirty": True,
            },
        )
        wait(status, lambda v: not v["enabled"])
        wait(lambda: closed(second), bool)
        stopped = status()
        assert stopped["granted_binding"] is None and stopped["activity_count"] > 0
        case("agent-activity-survives-revoke")
        case("source-edit-revokes")
        region_peer = enable(True)
        click("ui.mcp_close")
        wait(status, lambda v: not v["dialog_open"])
        region_before = rpc("editor.get_source")
        click("ui.region.2")
        region_disabled = (
            source.replace("# region Model", "# region [disabled] Model").replace(
                "model = Box(20,10,5)", "#| model = Box(20,10,5)"
            )
            + "# changed"
        )
        region_after = wait(
            lambda: rpc("editor.get_source"), lambda v: v["source"] == region_disabled
        )
        assert region_after["revision"] > region_before["revision"]
        wait(status, lambda v: not v["enabled"])
        wait(lambda: closed(region_peer), bool)
        click("ui.region.2")
        wait(
            lambda: rpc("editor.get_source"),
            lambda v: v["source"] == source + "# changed",
        )
        case("region-checkbox-revokes-source-grant")
        third = enable(True)
        rpc("editor.select_tab", {"id": private})
        wait(status, lambda v: not v["enabled"])
        wait(lambda: closed(third), bool)
        case("tab-change-revokes")
        fourth = enable()
        request_close(focus())
        wait(
            lambda: rpc("ui.state"),
            lambda v: v["close_prompt"]
            and not v["incoming_mcp"]["dialog_open"]
            and any(x["command"] == "ui.close_discard" for x in v["controls"]),
        )
        wait(lambda: closed(fourth), bool)
        case("application-close-revokes-endpoint")
        click("ui.close_cancel")
        wait(lambda: rpc("ui.state"), lambda v: not v["close_prompt"])
        assert not status()["enabled"] and closed(fourth)
        assert rpc("editor.tabs")["active"] == private
        case("cancel-close-keeps-access-revoked")

        # Explicit proposal mode; only local pointer review can apply or reject.
        def proposal_args(text):
            return {
                "tab_id": rpc("editor.tabs")["active"],
                "revision": rpc("editor.get_source")["revision"],
                "source": text,
            }

        def denied_tool(endpoint, name, args):
            result = modern(
                endpoint, "tools/call", {"name": name, "arguments": args}, name
            )
            assert "error" in result or result.get("result", {}).get("isError") is True

        original = rpc("editor.get_source")
        peer = enable(True, True)
        assert tools(peer) == {
            "app_info",
            "connection_status",
            "editor_tabs",
            "editor_read",
            "editor_propose",
        }
        denied_tool(
            peer,
            "editor_propose",
            {**proposal_args("candidate"), "replace_dirty": True},
        )
        denied_tool(
            peer,
            "editor_propose",
            {**proposal_args("candidate"), "revision": original["revision"] + 1},
        )
        accepted = call(peer, "editor_propose", proposal_args("# first candidate"))
        assert accepted["state"] == "pending_local_review"
        wait(status, lambda v: v["proposal_pending"])
        assert rpc("editor.get_source") == original
        denied_tool(peer, "editor_approve", {"proposal_id": accepted["proposal_id"]})
        denied_tool(peer, "editor_propose", proposal_args("# second candidate"))
        assert not rpc("ui.state")["ai_origin"]
        case("proposal-staged-without-mutation")
        click("ui.mcp_reject")
        wait(status, lambda v: not v["enabled"])
        wait(lambda: closed(peer), bool)
        assert rpc("editor.get_source") == original
        case("proposal-local-reject")
        peer = enable(True, True)
        candidate = "# AI source café\nfrom cbpf import Box\n# region Model\nmodel = Box(20,10,5)\n# endregion\n"
        accepted = call(peer, "editor_propose", proposal_args(candidate))
        wait(status, lambda v: v["proposal_pending"])
        assert rpc("editor.get_source") == original
        ticket = rpc("ui.screenshot")
        image = wait(
            lambda: rpc("ui.screenshot_status", {"capture_id": ticket["capture_id"]}),
            lambda v: v["state"] != "running",
            25,
        )
        assert image["state"] == "success"
        Path("native-incoming-proposal.png").write_bytes(
            base64.b64decode(image["image"]["base64"], validate=True)
        )
        click("ui.mcp_apply")
        wait(status, lambda v: not v["enabled"])
        wait(lambda: closed(peer), bool)
        updated = rpc("editor.get_source")
        assert (
            updated["source"] == candidate
            and updated["revision"] > original["revision"]
        )
        assert rpc("ui.state")["ai_origin"]
        if status()["dialog_open"]:
            click("ui.mcp_close")
            wait(status, lambda v: not v["dialog_open"])
        click("ui.region.2")
        disabled_candidate = candidate.replace(
            "# region Model", "# region [disabled] Model"
        ).replace("model = Box(20,10,5)", "#| model = Box(20,10,5)")
        wait(
            lambda: rpc("editor.get_source"),
            lambda v: v["source"] == disabled_candidate,
        )
        assert rpc("ui.state")["ai_origin"]
        assert not {c["id"]: c for c in rpc("app.commands")}["build.start"]["enabled"]
        click("ui.region.2")
        updated = wait(
            lambda: rpc("editor.get_source"), lambda v: v["source"] == candidate
        )
        assert rpc("ui.state")["ai_origin"]
        case("region-toggle-preserves-ai-origin")
        rpc(
            "editor.set_source",
            {
                "source": candidate + "# local edit",
                "expected_revision": updated["revision"],
                "replace_dirty": True,
            },
        )
        assert rpc("ui.state")["ai_origin"]
        case("proposal-local-apply-origin-guard")
        rpc("editor.select_tab", {"id": binding["tab_id"]})
        assert not rpc("ui.state")["ai_origin"]
        assert rpc("editor.get_source")["source"] == source + "# changed"
        case("proposal-other-tab-preserved")
        peer = enable(True, True)
        original = rpc("editor.get_source")
        call(peer, "editor_propose", proposal_args("# stale candidate"))
        wait(status, lambda v: v["proposal_pending"])
        rpc(
            "editor.set_source",
            {
                "source": original["source"] + "# local edit",
                "expected_revision": original["revision"],
                "replace_dirty": True,
            },
        )
        wait(status, lambda v: not v["enabled"])
        wait(lambda: closed(peer), bool)
        assert not status()["proposal_pending"]
        assert rpc("editor.get_source")["source"] == original["source"] + "# local edit"
        case("proposal-stale-revocation")
        # A separate, explicit model grant uses the same server and the actual ACP process.
        wait(status, lambda v: v["lifecycle"] == "off")
        if status()["dialog_open"]:
            click("ui.mcp_close")
            wait(status, lambda v: not v["dialog_open"])
        before_models = rpc("editor.tabs")
        before_source = rpc("editor.get_source")["source"]
        for suffix in (".models", ".models_done"):
            adapter.with_suffix(suffix).unlink(missing_ok=True)
        click("ui.tools_menu")
        click("ui.assistant_dialog")
        wait(status, lambda v: v["assistant"]["open"])
        click("ui.assistant_connect")
        ready = wait(status, lambda v: v["assistant"]["chat"]["phase"] == "Ready", 30)
        assert ready["enabled"] and ready["assistant_grant"] and ready["model_mode"]
        assert ready["assistant_tools"] == "used"
        screenshot("connected-model-access")
        assert not ready["sharing_source"] and not ready["proposal_mode"]
        proof = json.loads(adapter.with_suffix(".models").read_text(encoding="utf-8"))
        after_models = rpc("editor.tabs")
        assert after_models["active"] == before_models["active"]
        assert rpc("editor.get_source")["source"] == before_source
        new_tabs = [
            t
            for t in after_models["tabs"]
            if t["id"] not in {m["id"] for m in before_models["tabs"]}
        ]
        assert len(new_tabs) == 1 and new_tabs[0]["name"] == "Agent fixture"
        rpc("editor.select_tab", {"id": private})
        assert status()["enabled"] and status()["model_mode"]
        unrelated = rpc("editor.get_source")["source"]
        type_control("ui.assistant_prompt", "update fixture")
        click("ui.assistant_send")
        wait(
            status,
            lambda v: v["assistant"]["chat"]["phase"] == "Ready"
            and v["assistant"]["chat"]["turn_count"] == 1,
            150 if worker_identity else 30,
        )
        assert adapter.with_suffix(".models_done").is_file()
        assert rpc("editor.get_source")["source"] == unrelated
        assert status()["enabled"] and status()["model_mode"]
        rpc("editor.select_tab", {"id": new_tabs[0]["id"]})
        assert rpc("editor.get_source")["source"].startswith("# agent-updated fixture")
        assert rpc("ui.state")["ai_origin"]
        if worker_identity:
            validated = json.loads(
                adapter.with_suffix(".validation_done").read_text(encoding="utf-8")
            )
            current = rpc("ui.state")["validation"]
            assert current == validated, (current, validated)
            click("ui.validation_status")
            wait(lambda: rpc("ui.state"), lambda v: v["output_tab"] == "problems")
            screenshot("assistant-validated-model-problems")
            case("assistant-model-validate-and-correct")
        assert not {c["id"]: c for c in rpc("app.commands")}["build.start"]["enabled"]
        assert any(
            a["operation"] == "model_update" and a["outcome"] == "Completed on owner"
            for a in status()["activity"]
        )
        assert any(
            a["operation"] == "model_update" and a["outcome"] == "Rejected"
            for a in status()["activity"]
        )
        click("ui.assistant_disconnect")
        wait(
            status,
            lambda v: not v["enabled"]
            and not v["model_mode"]
            and not v["assistant"]["chat"]["active"],
        )
        wait(lambda: closed((proof["port"], None)), bool)
        click("ui.assistant_close")
        wait(status, lambda v: not v["assistant"]["open"])
        case("assistant-model-authoring-without-view-coupling")
        if worker_identity:
            before = rpc("editor.get_source")
            bad = "# café\nx = )\n"
            rpc(
                "editor.set_source",
                {
                    "source": bad,
                    "expected_revision": before["revision"],
                    "replace_dirty": True,
                },
            )
            exact = rpc("editor.get_source")
            invalid = wait(
                lambda: rpc("ui.state")["validation"],
                lambda v: v["status"] == "invalid"
                and any(row["line"] == 2 for row in v["diagnostics"]),
                30,
            )
            index = next(
                i for i, row in enumerate(invalid["diagnostics"]) if row["line"] == 2
            )
            click("ui.editor_validation_status")
            click(f"ui.diagnostic_jump.{index}")
            selected = wait(
                lambda: rpc("ui.state"),
                lambda v: v["source_selection"] == {"anchor": 7, "cursor": 12},
                10,
            )
            assert rpc("editor.get_source") == exact and selected["ai_origin"]
            screenshot("diagnostic-source-navigation")
            rpc(
                "editor.set_source",
                {
                    "source": "x = 1\n",
                    "expected_revision": exact["revision"],
                    "replace_dirty": True,
                },
            )
            wait(
                lambda: rpc("ui.state"),
                lambda v: v["validation"]["status"] == "valid"
                and not any(
                    c["command"].startswith("ui.diagnostic_jump.")
                    for c in v["controls"]
                ),
                30,
            )
            assert rpc("ui.state")["ai_origin"]
            case("diagnostic-navigation-exact-revision")
        fifth = enable()
        request_close(focus())
        wait(
            lambda: rpc("ui.state"),
            lambda v: v["close_prompt"] and not v["incoming_mcp"]["dialog_open"],
        )
        wait(lambda: closed(fifth), bool)
        click("ui.close_discard")
        assert process.wait(timeout=15) == 0
        case("application-close-revokes")
        evidence["result"] = "passed"
    except Exception:
        if rpc is not None and process.poll() is None:
            try:
                evidence["failure"] = assistant_observation(rpc("ui.state"), last_click)
            except Exception as error:
                evidence["failure"] = {
                    "target": last_click,
                    "observation_error": type(error).__name__,
                }
        raise
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
        fake.cleanup()
        Path("build/incoming-mcp-ui.json").write_text(
            json.dumps(evidence, indent=2), encoding="utf-8"
        )


if __name__ == "__main__":
    main()
