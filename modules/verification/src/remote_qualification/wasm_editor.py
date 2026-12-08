"""Actual local WASM Run UI; no simulated CAD peer and no remote execution grant."""

import base64
import json
import os
import queue
import secrets
import socket
import subprocess
import sys
import threading
import time
from collections.abc import Callable
from pathlib import Path
from typing import TypeVar

from .desktop_controls import click_control, focus_editor
from .paths import FIXTURES

T = TypeVar("T")


def wait(
    action: Callable[[], T],
    predicate: Callable[[T], bool],
    seconds: float = 60,
    *,
    label: str = "editor state",
) -> T:
    """Poll a bounded editor operation until the expected condition is met."""
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = action()
        if predicate(value):
            return value
        time.sleep(0.1)
    raise TimeoutError(f"Expected {label} not reached")


def wait_for_connection(
    rpc: Callable[..., dict], expected: dict[str, str], seconds: float = 90
) -> dict:
    """Wait for the exact desktop binding and a writable editor."""

    def ready():
        state = rpc("connection.status")
        if state["state"] != "connected" or state["document"] != expected:
            return None
        assert state["mode"] == "wasm-preview", state
        commands = {v["id"]: v for v in rpc("app.commands")}
        return state if commands["editor.set_source"]["enabled"] else None

    return wait(
        ready, bool, seconds, label="exact CAD connection and editor availability"
    )


def wait_for_run_ready(rpc: Callable[..., dict], seconds: float = 30) -> dict:
    """Observe quiescent validation before one deliberate local Run click.

    Pending validation may become in-flight between press and release; the
    shared Runtime owner correctly disables Run during that dispatch. Do not
    race the debounce or retry a missed click. Include pending work on other
    open tabs, and do not require a successful validation outcome.
    """
    previous_frame = None

    def ready(state):
        nonlocal previous_frame
        controls = [
            c
            for c in state["controls"]
            if c["command"] == "build.start" and c["enabled"] is True
        ]
        if state["validation_busy"] is not False or len(controls) != 1:
            previous_frame = None
            return False
        frame = state["frame"]
        if previous_frame is None:
            previous_frame = frame
            return False
        return frame > previous_frame

    return wait(
        lambda: rpc("ui.state"),
        ready,
        seconds,
        label="local Run ready with validation quiescent",
    )


def read_only_refresh_trace(state: dict) -> bool:
    """Require one completed desktop inspection, not a preceding CAD Run."""
    trace = state["communication_timeline"]
    rows = trace["rows"]
    requests = [r for r in rows if r["direction"] == "TX attempt"]
    replies = [r for r in rows if r["direction"] == "RX result"]
    expected = [
        "initialize",
        "tools/list",
        "tools/call execute document.revision",
        "tools/call version",
        "tools/call execute parameters.list",
        "tools/call version",
        "tools/call execute document.revision",
    ]
    return (
        trace["dropped"] == 0
        and [r["operation"] for r in requests] == expected
        and [r["operation"] for r in replies] == expected
        and all(r["scope"] == "Desktop" for r in requests + replies)
        and len({r["session"] for r in requests + replies}) == 1
        and all(r["status"] == "ok" for r in replies)
        and [r["id"] for r in requests] == [r["id"] for r in replies]
        and "run.started" not in state["communication"]
    )


def project_observation(state: dict) -> dict:
    """Bounded fixture diagnostics; exclude source, paths and CAD payloads."""
    names = {
        "execution.set_mode",
        "ui.execution_mode.wasm-preview",
        "connection.connect",
        "build.start",
        "ui.project_settings",
        "ui.project_close",
        "ui.problems_tab",
        "ui.parameters_tab",
        "ui.parameter_refresh",
        "ui.validate_project",
    }
    return {
        "frame": state["frame"],
        "pointer_down": state.get("pointer_down"),
        "pointer_pos": state.get("pointer_pos"),
        "pixels_per_point": state.get("pixels_per_point"),
        "project": state["project"],
        "explorer": state["explorer"],
        "file_busy": state["file_busy"],
        "validation_busy": state.get("validation_busy"),
        "validation": {
            key: state.get("validation", {}).get(key)
            for key in ("status", "stage", "revision")
        },
        "output_tab": state["output_tab"],
        "controls": [
            {
                "command": c["command"],
                "enabled": c["enabled"],
                "hovered": c.get("hovered"),
                "rect": c["rect"],
            }
            for c in state["controls"]
            if c["command"] in names
        ],
    }


def retain_editor_failure(rpc: Callable[..., dict], output: Path, phase: str) -> None:
    """Retain failure-only evidence without replacing the original exception."""
    try:
        state = rpc("ui.state")
        observation = project_observation(state)
        # Exact fixture only: retain bounded host phase metadata, no source,
        # request bodies, raw guest output, or arbitrary communication text.
        observation["private_cad_trace"] = [
            line[:256]
            for line in state.get("communication", "").splitlines()
            if line.startswith("Private CAD ")
        ][-100:]
        observation["phase"] = phase
        observation["mode"] = rpc("connection.status")["mode"]
        build = rpc("build.status")
        observation["build"] = {"job_id": build["job_id"], "state": build["state"]}
        (output / "wasm-editor-failure.json").write_text(
            json.dumps(observation, indent=2), encoding="utf-8"
        )
        print(f"Editor state at failure: {observation}", flush=True)
        ticket = rpc("ui.screenshot")
        capture = wait(
            lambda: rpc("ui.screenshot_status", {"capture_id": ticket["capture_id"]}),
            lambda v: v["state"] != "running",
            25,
            label="editor failure screenshot",
        )
        if capture["state"] == "success":
            (output / "wasm-editor-failure.png").write_bytes(
                base64.b64decode(capture["image"]["base64"], validate=True)
            )
    except Exception as error:
        print(
            f"Editor failure evidence unavailable: {type(error).__name__}", flush=True
        )


def prepare_agent_peer(root: Path, launch_env: dict[str, str]) -> Path:
    """Discover the actual local ACP adapter on both qualification platforms."""
    prefix = root / "agent-fixture"
    prefix.mkdir()
    peer = prefix / "codex-acp"
    source = (FIXTURES / "acp_local_run_peer.py").read_text(encoding="utf-8")
    if os.name == "nt":
        peer = peer.with_suffix(".py")
        peer.write_text(source, encoding="utf-8")
        package = prefix / "node_modules" / "@agentclientprotocol" / "codex-acp"
        (package / "dist").mkdir(parents=True)
        (prefix / "codex-acp.cmd").write_text("@exit /b 91\n", encoding="utf-8")
        (package / "package.json").write_text(
            json.dumps(
                {
                    "name": "@agentclientprotocol/codex-acp",
                    "bin": {"codex-acp": "dist/index.js"},
                }
            ),
            encoding="utf-8",
        )
        (package / "dist/index.js").write_text(
            "const { spawn } = require('node:child_process');\n"
            f"const child = spawn({json.dumps(sys.executable)}, "
            f"[{json.dumps(str(peer))}], {{stdio: 'inherit', windowsHide: true}});\n"
            "child.on('exit', code => process.exit(code === null ? 1 : code));\n",
            encoding="utf-8",
        )
    else:
        peer.write_text(f"#!{sys.executable}\n" + source, encoding="utf-8")
        peer.chmod(0o700)
    launch_env["PATH"] = str(prefix) + os.pathsep + launch_env.get("PATH", "")
    return peer.with_suffix(".authored.json")


def qualify(
    binary: Path,
    cli: Path,
    cad_port: int,
    cad_token: str,
    report: Path,
    env: dict[str, str],
    root: Path,
) -> None:
    """Qualify the WASM editor and its native CAD interaction."""

    def exchange(port, request):
        with socket.create_connection(("127.0.0.1", port), timeout=10) as sock:
            sock.sendall(json.dumps(request).encode() + b"\n")
            with sock.makefile("rb") as stream:
                return json.loads(stream.readline(16 * 1024 * 1024))

    def cad(method, params=None):
        response = exchange(
            cad_port,
            {"id": 1, "method": method, "params": params or {}, "token": cad_token},
        )
        if response.get("ok") is not True:
            raise RuntimeError(f"Fixture CAD command {method} failed")
        return response["result"]

    def execute(command, params=None):
        return cad("engine.execute", {"command": command, "params": params or {}})

    execute("file.new", {"name": "WASM editor sentinel", "new_tab": True})
    execute("solid.box", {"length": 7, "width": 8, "height": 9})
    original = cad("document.revision")
    original_geometry = execute("inspect.measure")
    assert original_geometry["body_count"] == 1
    assert abs(original_geometry["bodies"][0]["volume_mm3"] - 504) < 0.001

    features = json.loads(
        subprocess.check_output([str(binary), "--features-json"], timeout=15)
    )
    integrated = features["incoming_mcp"] is True
    token = secrets.token_hex(32)
    workspace = root / "editor-source"
    workspace.mkdir()
    launch_env = dict(
        env,
        FORGE_REMOTE_CONTROL_TOKEN=token,
        FORGE_REMOTE_CLI=str(cli),
        FORGE_REMOTE_CAD_PORT=str(cad_port),
        FORGE_REMOTE_WORKSPACE=str(workspace),
    )
    authored_marker = prepare_agent_peer(root, launch_env) if integrated else None
    with Path("build/logs/wasm-editor.log").open("w", encoding="utf-8") as log:
        process = subprocess.Popen(
            [str(binary)],
            env=launch_env,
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
        phase = "editor startup"
        try:
            port = lines.get(timeout=60)
            assert port is not None, "Editor exited before control startup"
            request_id = 0

            def rpc(method, params=None, error=None):
                nonlocal request_id
                request_id += 1
                response = exchange(
                    port,
                    {
                        "jsonrpc": "2.0",
                        "id": request_id,
                        "method": method,
                        "params": params or {},
                        "token": token,
                    },
                )
                assert response["id"] == request_id, response
                if error is not None:
                    assert response["error"]["code"] == error, response
                    return
                assert "error" not in response, response
                return response["result"]

            def focus():
                return focus_editor(process.pid)

            def click(name):
                nonlocal phase
                phase = name
                if name == "build.start":
                    ready = wait_for_run_ready(rpc)
                    print(
                        f"Run readiness: frame={ready['frame']} "
                        f"validation_busy={ready['validation_busy']}",
                        flush=True,
                    )
                print(f"WASM editor local click: {name}", flush=True)
                click_control(rpc, focus(), name, timeout=20)

            def source(value):
                old = rpc("editor.get_source")
                return rpc(
                    "editor.set_source",
                    {
                        "source": value,
                        "expected_revision": old["revision"],
                        "replace_dirty": True,
                    },
                )["revision"]

            def connect():
                desktop = cad("document.revision")
                expected = {
                    "document_id": desktop["document_id"],
                    "revision": str(desktop["revision"]),
                }
                before = rpc("connection.status")
                # A stale connected observation cannot prove a fresh local Connect.
                assert (
                    before["state"] != "connected" or before["document"] != expected
                ), before
                started = time.monotonic()
                click("connection.connect")
                wait_for_connection(rpc, expected)
                print(
                    f"WASM editor exact connection ready: {time.monotonic() - started:.1f}s",
                    flush=True,
                )

            def run(expected):
                started = time.monotonic()
                print(f"WASM editor Run expecting {expected}", flush=True)
                before = rpc("build.status")
                assert before["state"] != "running", before
                print(
                    f"Run before click: job_id={before['job_id']} state={before['state']}",
                    flush=True,
                )
                click("build.start")
                busy = wait(
                    lambda: rpc("build.status"),
                    lambda v: v["state"] == "running"
                    and v["job_id"] == before["job_id"] + 1,
                    15,
                    label="local Run started",
                )
                frame = rpc("ui.state")["frame"]
                # A subsequent actual frame is observable even during a worker operation.
                wait(
                    lambda: rpc("ui.state"),
                    lambda v: v["frame"] > frame,
                    10,
                    label="responsive frame during Run",
                )
                result = wait(
                    lambda: rpc("build.status"),
                    lambda v: v["state"] != "running",
                    label="local Run finished",
                )
                assert (
                    result["job_id"] == busy["job_id"] and result["state"] == expected
                ), result
                print(
                    f"WASM editor Run {expected}: {time.monotonic() - started:.1f}s",
                    flush=True,
                )
                return rpc("ui.state")

            wait(lambda: rpc("ui.state"), lambda v: v["frame"] > 0)
            assert rpc("connection.status")["mode"] == "native"
            box = "from cbpf import Box\nprint('generic-editor-output')\nmodel = Box(60,40,10,name='FixtureBody')\n"
            shared_runtime_reused = False
            if integrated:
                # The actual editor must compile and validate while disconnected.
                # Connect must then reuse that very same compiled Runtime.
                tabs = execute("document.list")
                before_validation = execute("inspect.measure")
                revision = source(box)
                phase = "offline shared Runtime validation"
                wait(
                    lambda: rpc("ui.state")["validation"],
                    lambda v: v["status"] == "valid"
                    and v["stage"] == "syntax"
                    and v["cad_executed"] is False,
                    90,
                    label="offline syntax validation",
                )
                assert rpc("connection.status")["state"] == "disconnected"
                assert execute("document.list") == tabs
                assert execute("inspect.measure") == before_validation
            rpc("execution.set_mode", {"mode": "wasm-preview"}, error=-32000)
            click("execution.set_mode")
            click("ui.execution_mode.wasm-preview")
            wait(
                lambda: rpc("connection.status"),
                lambda v: v["mode"] == "wasm-preview",
                label="local WASM mode selection",
            )
            connect()
            if integrated:
                assert (
                    "Compiling qualified public WASM Runtime"
                    not in rpc("ui.state")["communication"]
                )
                shared_runtime_reused = True
            else:
                revision = source(box)
            command = wait(
                lambda: next(
                    v for v in rpc("app.commands") if v["id"] == "build.start"
                ),
                lambda v: v["enabled"],
                30,
                label="local Run available after validation",
            )
            assert not command["remote"]
            before = execute("document.list")
            rpc("build.start", error=-32000)
            assert execute("document.list") == before
            state = run("success")
            assert "Shared WASM generic Run" in state["communication"]
            assert "command.request call=1 solid.box" in state["communication"]
            assert "command.response call=1 solid.box" in state["communication"]
            assert "run.completed" in state["communication"]
            retained = state["run_history"]["selected"]
            assert retained["runtime"]["status"] == "completed"
            assert (
                retained["runtime"]["dispatched"]
                == retained["runtime"]["delivered"]
                == 2
            )
            assert (
                retained["runtime"]["request_bytes"] > 0
                and retained["runtime"]["response_bytes"] > 0
            )
            assert (
                retained["runtime"]["events_dropped"] == 0
                and retained["runtime"]["sink_failed"] is False
            )
            assert "generic-editor-output" in retained["output"]
            assert retained["current_revision"] is True
            assert retained["measurement"]["state"] == "available"
            assert (
                abs(
                    retained["measurement"]["measurement"]["bodies"][0]["volume_mm3"]
                    - 24000
                )
                < 0.001
            )
            published = cad("document.revision")
            assert published["document_id"] != original["document_id"]
            generated = next(
                row
                for row in execute("document.list")["documents"]
                if row["document_id"] == published["document_id"]
            )
            assert generated["path"] is None
            assert "Direct desktop MCP: new document" in state["communication"]
            assert "Private CAD phase: save" not in state["communication"]
            assert "Private CAD phase: reopen" not in state["communication"]
            geometry = execute("inspect.measure")
            assert geometry["body_count"] == 1
            assert abs(geometry["bodies"][0]["volume_mm3"] - 24000) < 0.001

            execute("document.activate", {"document_id": original["document_id"]})
            assert cad("document.revision")["revision"] == original["revision"]
            assert execute("inspect.measure") == original_geometry
            connect()
            source("from _forge_host import call\ncall('document.open','{}')\n")
            tabs = execute("document.list")
            failed = run("unknown_or_failed")
            assert (
                failed["run_history"]["selected"]["measurement"]["state"]
                == "unavailable"
            )
            assert failed["run_history"]["selected"]["runtime"]["status"] == "denied"
            assert failed["run_history"]["selected"]["runtime"]["delivered"] == 0
            assert "command.denied" in failed["communication"]
            assert "Direct desktop Run refused" in failed["communication"]
            assert execute("document.list") == tabs
            assert execute("inspect.measure") == original_geometry
            connect()
            source("from cbpf import Box\nmodel = Box(17,21,3,name='RecoveredBody')\n")
            recovered = run("success")
            assert (
                recovered["run_history"]["selected"]["runtime"]["status"] == "completed"
            )
            assert (
                abs(execute("inspect.measure")["bodies"][0]["volume_mm3"] - 1071)
                < 0.001
            )
            # The same editor, actual catalog source, and read-only parameter observation.
            catalog_path = FIXTURES / "catalog/simple-box/model.py"
            exact = catalog_path.read_bytes()
            catalog = exact.decode("utf-8")
            assert catalog.count("height_mm = 10.0") == 1
            catalog_results = []
            for height, authored in [
                (10, catalog),
                (15, catalog.replace("height_mm = 10.0", "height_mm = 15.0")),
            ]:
                execute("document.activate", {"document_id": original["document_id"]})
                assert cad("document.revision")["revision"] == original["revision"]
                assert execute("inspect.measure") == original_geometry
                connect()
                source(authored)
                rpc("build.start", error=-32000)
                observed = run("success")
                retained_catalog = observed["run_history"]["selected"]
                assert retained_catalog["runtime"]["status"] == "completed"
                assert retained_catalog["runtime"]["delivered"] == 5
                assert retained_catalog["current_revision"] is True
                assert retained_catalog["parameters"]["state"] == "available"
                expected_values = {"length_mm": 40, "width_mm": 30, "height_mm": height}
                for rows in (
                    observed["parameters"],
                    retained_catalog["parameters"]["parameters"],
                ):
                    user = {r["name"]: r for r in rows if r["source"] == "user"}
                    assert set(user) == set(expected_values), user
                    for name, value in expected_values.items():
                        assert user[name]["unit"] == "mm"
                        assert float(user[name]["expression"]) == value
                assert observed["parameter_pending"] is None
                geometry_catalog = execute("inspect.measure")
                body = geometry_catalog["bodies"][0]
                assert geometry_catalog["body_count"] == 1 and body["closed"]
                assert abs(body["volume_mm3"] - 40 * 30 * height) < 0.001
                for actual, expected in zip(
                    body["bbox"]["min"] + body["bbox"]["max"],
                    [-20, -15, 0, 20, 15, height],
                ):
                    assert abs(actual - expected) < 0.00001
                # Inspect the exact bound published design via the existing UI.
                # This must not run Python, change the document or enable edits.
                revision_before_refresh = cad("document.revision")
                tabs_before_refresh = execute("document.list")
                click("ui.parameters_tab")
                before_refresh = rpc("ui.state")
                assert not read_only_refresh_trace(before_refresh)
                build_before_refresh = rpc("build.status")
                connection_before_refresh = rpc("connection.status")
                click("ui.parameter_refresh")

                def refresh_completed():
                    state = rpc("ui.state")
                    if (
                        state["frame"] > before_refresh["frame"]
                        and rpc("connection.status") == connection_before_refresh
                        and read_only_refresh_trace(state)
                    ):
                        return state
                    return None

                refreshed = wait(
                    refresh_completed,
                    bool,
                    label="read-only WASM parameter refresh",
                )
                assert rpc("build.status") == build_before_refresh
                assert refreshed["parameter_table"] == observed["parameter_table"]
                assert refreshed["parameters"] == observed["parameters"]
                assert refreshed["parameter_pending"] is None
                assert refreshed["run_history"]["selected"] == retained_catalog
                assert cad("document.revision") == revision_before_refresh
                assert execute("document.list") == tabs_before_refresh
                assert execute("inspect.measure") == geometry_catalog
                catalog_results.append(
                    {
                        "height_mm": height,
                        "geometry": geometry_catalog,
                        "retained": retained_catalog,
                        "read_only_refresh": True,
                    }
                )
            assert catalog_path.read_bytes() == exact
            # Actual project Run: original entry bytes, local import closure, and
            # an unsaved helper overlay. No native fallback or remote Run grant.
            project_dir = workspace
            entry = project_dir / "model.py"
            helper = project_dir / "Helper.py"
            entry_bytes = b"from Helper import make\nmodel = make()\n"
            helper_bytes = (
                b"from cbpf import Box\n"
                b"def make():\n    return Box(10,20,3,name='ProjectBody')\n"
            )
            entry.write_bytes(entry_bytes)
            helper.write_bytes(helper_bytes)
            (project_dir / "proj.yml").write_text(
                "schema: 1\nentry: model.py\nimport_paths: [.]\n",
                encoding="utf-8",
            )
            # Test control may open within its explicitly granted fixture
            # workspace; project Run remains a local UI action.
            rpc("editor.open", {"path": entry.name})
            assert rpc("editor.get_source")["source"] == entry_bytes.decode()
            click("ui.project_settings")
            wait(
                lambda: rpc("ui.state")["project"],
                lambda v: v["visible"]
                and v["loaded"]
                and not v["busy"]
                and not v["dirty"]
                and not v["error"]
                and v["path_count"] == 1,
                label="loaded project settings",
            )
            wait(
                lambda: rpc("ui.state")["explorer"],
                lambda v: v["visible"] and v["loaded"] and not v["busy"],
                label="loaded project Explorer",
            )
            click("ui.project_close")
            wait(
                lambda: rpc("ui.state")["project"],
                lambda v: not v["visible"],
                label="closed project settings",
            )
            print("Local project settings and Explorer loaded", flush=True)
            project_ui = {
                "settings_loaded": True,
                "explorer_loaded": True,
                "validation_requested": False,
            }
            if integrated:
                click("ui.problems_tab")

                def can_validate():
                    return any(
                        c["command"] == "ui.validate_project" and c["enabled"]
                        for c in rpc("ui.state")["controls"]
                    )

                tabs = execute("document.list")
                before_validation = execute("inspect.measure")
                wait(can_validate, bool, 30)
                click("ui.validate_project")
                wait(can_validate, lambda enabled: not enabled, 15)
                wait(can_validate, bool, 90)
                assert execute("document.list") == tabs
                assert execute("inspect.measure") == before_validation
                project_ui["validation_requested"] = True
            project_results = []
            previous_project = None
            for width in (10, 15):
                if width == 15:
                    rpc("editor.open", {"path": helper.name})
                    source(helper_bytes.decode().replace("Box(10,", "Box(15,"))
                    rpc("editor.open", {"path": entry.name})
                    assert rpc("editor.get_source")["source"] == entry_bytes.decode()
                if previous_project is None:
                    execute(
                        "document.activate", {"document_id": original["document_id"]}
                    )
                    assert cad("document.revision")["revision"] == original["revision"]
                    assert execute("inspect.measure") == original_geometry
                    connect()
                else:
                    # The next Run must work from the previous generated tab,
                    # without resetting to the unsaved sentinel or reconnecting.
                    assert cad("document.revision") == previous_project
                    assert execute("inspect.measure") == project_results[0]["geometry"]
                    connection = rpc("connection.status")
                    assert connection["state"] == "connected", connection
                    assert connection["document"] == {
                        "document_id": previous_project["document_id"],
                        "revision": str(previous_project["revision"]),
                    }, connection
                rpc("build.start", error=-32000)
                observed = run("success")
                retained_project = observed["run_history"]["selected"]
                assert "Prepared project: 2 files" in observed["communication"]
                assert retained_project["runtime"]["status"] == "completed"
                assert retained_project["runtime"]["delivered"] == 2
                geometry_project = execute("inspect.measure")
                assert geometry_project["body_count"] == 1
                body = geometry_project["bodies"][0]
                assert body["closed"]
                assert abs(body["volume_mm3"] - width * 20 * 3) < 0.001
                assert (
                    abs(
                        retained_project["measurement"]["measurement"]["bodies"][0][
                            "volume_mm3"
                        ]
                        - width * 20 * 3
                    )
                    < 0.001
                )
                current_project = cad("document.revision")
                assert current_project["document_id"] != original["document_id"]
                if previous_project is not None:
                    assert (
                        current_project["document_id"]
                        != previous_project["document_id"]
                    )
                    tabs = execute("document.list")
                    expected_ids = {
                        original["document_id"],
                        previous_project["document_id"],
                        current_project["document_id"],
                    }
                    actual_ids = {doc["document_id"] for doc in tabs["documents"]}
                    assert expected_ids <= actual_ids, tabs
                    execute(
                        "document.activate",
                        {"document_id": previous_project["document_id"]},
                    )
                    assert cad("document.revision") == previous_project
                    assert execute("inspect.measure") == project_results[0]["geometry"]
                project_results.append(
                    {
                        "width_mm": width,
                        "geometry": geometry_project,
                        "retained": retained_project,
                        "desktop": current_project,
                    }
                )
                previous_project = current_project
            assert entry.read_bytes() == entry_bytes
            assert helper.read_bytes() == helper_bytes
            # Missing import must fail before any private CAD transaction.
            execute("document.activate", {"document_id": original["document_id"]})
            connect()
            source("from MissingHelper import make\nmodel = make()\n")
            tabs = execute("document.list")
            previous = rpc("build.status")["job_id"]
            click("build.start")
            failure = wait(
                lambda: rpc("build.status"),
                lambda v: v["job_id"] != previous and v["state"] != "running",
                30,
            )
            assert failure["state"] == "unknown_or_failed", failure
            assert execute("document.list") == tabs
            assert execute("inspect.measure") == original_geometry
            assert "command.request" not in rpc("ui.state")["communication"]
            assert entry.read_bytes() == entry_bytes
            assert helper.read_bytes() == helper_bytes
            agent_results = []
            if integrated:
                connect()
                before_authoring = execute("document.list")
                before_job = rpc("build.status")["job_id"]
                click("ui.tools_menu")
                click("ui.assistant_dialog")
                wait(
                    lambda: rpc("ui.state")["incoming_mcp"]["assistant"],
                    lambda value: value["open"],
                )
                click("ui.assistant_refresh")
                wait(
                    lambda: rpc("ui.state")["incoming_mcp"]["assistant"],
                    lambda value: value["scanned"],
                )
                click("ui.assistant_agent.codex")
                click("ui.assistant_connect")
                wait(
                    lambda: rpc("ui.state")["incoming_mcp"],
                    lambda value: value["assistant"]["chat"]["phase"] == "Ready"
                    and value["enabled"]
                    and value["model_mode"],
                    45,
                    label="actual ACP model authoring",
                )
                assert authored_marker is not None
                authorship = json.loads(authored_marker.read_text(encoding="utf-8"))
                assert [row["case"] for row in authorship] == [
                    "created",
                    "updated",
                    "denied",
                ]
                assert execute("document.list") == before_authoring
                assert rpc("build.status")["job_id"] == before_job
                expected_sources = [
                    "from cbpf import Box\nmodel = Box(1,2,3)\n",
                    "from cbpf import Box\nmodel = Box(4,5,6)\n",
                    "from _forge_host import call\ncall('document.open','{}')\n",
                ]
                for author, expected_source, volume in zip(
                    authorship, expected_sources, (6, 120, None), strict=True
                ):
                    tab = int(author["model_id"].removeprefix("model-"))
                    rpc("editor.select_tab", {"id": tab})
                    reviewed = rpc("editor.get_source")
                    assert reviewed["source"] == expected_source
                    assert rpc("ui.state")["ai_origin"]
                    before = execute("document.list")
                    prior = cad("document.revision")
                    prior_geometry = execute("inspect.measure")
                    rpc("build.start", error=-32000)
                    assert execute("document.list") == before
                    state = run(
                        "success" if volume is not None else "unknown_or_failed"
                    )
                    selected = state["run_history"]["selected"]
                    assert selected["assistant_origin"] is True
                    assert selected["model_id"] == author["model_id"]
                    assert selected["model_revision"] == author["revision"]
                    assert rpc("editor.get_source") == reviewed
                    assert rpc("ui.state")["ai_origin"]
                    if volume is None:
                        assert execute("document.list") == before
                        assert cad("document.revision") == prior
                        assert execute("inspect.measure") == prior_geometry
                        assert selected["runtime"]["status"] == "denied"
                        assert selected["measurement"]["state"] == "unavailable"
                    else:
                        measured = execute("inspect.measure")
                        assert measured["body_count"] == 1
                        assert measured["bodies"][0]["closed"] is True
                        assert abs(measured["bodies"][0]["volume_mm3"] - volume) < 0.001
                        assert selected["runtime"]["status"] == "completed"
                        assert selected["measurement"]["state"] == "available"
                        body = selected["measurement"]["measurement"]["bodies"][0]
                        assert abs(body["volume_mm3"] - volume) < 0.001
                    agent_results.append(
                        {
                            "case": author["case"],
                            "model_id": author["model_id"],
                            "model_revision": author["revision"],
                            "assistant_origin": True,
                            "volume_mm3": volume,
                            "remote_run_denied": True,
                            "source_preserved": True,
                            "published": volume is not None,
                        }
                    )
                click("ui.assistant_disconnect")
                wait(
                    lambda: rpc("ui.state")["incoming_mcp"],
                    lambda value: not value["enabled"]
                    and not value["assistant"]["chat"]["active"],
                )
                click("ui.assistant_close")
                wait(
                    lambda: rpc("ui.state")["incoming_mcp"]["assistant"],
                    lambda value: not value["open"],
                )
                # Retain actual Runs-panel evidence for the successful updated source.
                updated = authorship[1]
                rpc(
                    "editor.select_tab",
                    {"id": int(updated["model_id"].removeprefix("model-"))},
                )
                click("ui.runs_tab")
                wait(
                    lambda: rpc("ui.state"),
                    lambda value: value["output_tab"] == "runs"
                    and value["run_history"]["selected"]["assistant_origin"] is True
                    and value["run_history"]["selected"]["model_id"]
                    == updated["model_id"],
                    label="retained Assistant Run history",
                )
            focus()
            ticket = rpc("ui.screenshot")
            capture = wait(
                lambda: rpc(
                    "ui.screenshot_status", {"capture_id": ticket["capture_id"]}
                ),
                lambda v: v["state"] != "running",
                25,
            )
            assert capture["state"] == "success", capture
            Path("build/wasm-editor.png").write_bytes(
                base64.b64decode(capture["image"]["base64"], validate=True)
            )
            report.write_text(
                json.dumps(
                    {
                        "result": "passed",
                        "cases": [
                            "local-box",
                            "remote-denied",
                            "unsupported-no-publication",
                            "local-recovery",
                            "local-catalog-box",
                            "local-catalog-height-variant",
                            "local-project",
                            "local-project-unsaved-helper",
                            "local-project-missing-import",
                        ]
                        + (
                            [
                                "local-agent-created",
                                "local-agent-updated",
                                "local-agent-denied",
                            ]
                            if integrated
                            else []
                        ),
                        "agent_runs": agent_results,
                        "catalog": catalog_results,
                        "projects": project_results,
                        "project_ui": project_ui,
                        "shared_runtime_reused": shared_runtime_reused,
                        "source_revision": revision,
                        "original_geometry": original_geometry,
                        "published_geometry": geometry,
                        "retained": retained,
                        "recovery": recovered["run_history"]["selected"],
                    },
                    indent=2,
                )
            )
        except Exception:
            if rpc is not None:
                retain_editor_failure(rpc, report.parent, phase)
            raise
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=10)
