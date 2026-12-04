"""Actual local WASM Run UI; no simulated CAD peer and no remote execution grant."""
import base64
import json
from pathlib import Path
import queue
import secrets
import socket
import subprocess
import sys
import threading
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
if sys.platform == "win32":
    from windows_controls import WindowsControls
else:
    from x11_controls import click_control


def wait(action, predicate, seconds=60):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = action()
        if predicate(value):
            return value
        time.sleep(.1)
    raise TimeoutError("Expected editor state not reached")


def qualify(binary, cli, cad_port, cad_token, report, env, root):
    def exchange(port, request):
        with socket.create_connection(("127.0.0.1", port), timeout=10) as sock:
            sock.sendall(json.dumps(request).encode() + b"\n")
            with sock.makefile("rb") as stream:
                return json.loads(stream.readline(16 * 1024 * 1024))

    def cad(method, params=None):
        response = exchange(cad_port, {"id": 1, "method": method,
                            "params": params or {}, "token": cad_token})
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
    assert abs(original_geometry["bodies"][0]["volume_mm3"] - 504) < .001

    token = secrets.token_hex(32)
    workspace = root / "editor-source"
    workspace.mkdir()
    launch_env = dict(env, FORGE_REMOTE_CONTROL_TOKEN=token,
                      FORGE_REMOTE_CLI=str(cli), FORGE_REMOTE_CAD_PORT=str(cad_port),
                      FORGE_REMOTE_WORKSPACE=str(workspace))
    with Path("build/logs/wasm-editor.log").open("w", encoding="utf-8") as log:
        process = subprocess.Popen([str(binary)], env=launch_env, stdout=subprocess.PIPE,
                                   stderr=log, text=True, bufsize=1)
        lines = queue.Queue()
        def read_stdout():
            for line in process.stdout:
                if line.startswith("FORGE_REMOTE_CONTROL_PORT="):
                    lines.put(int(line.partition("=")[2]))
            lines.put(None)
        threading.Thread(target=read_stdout, daemon=True).start()
        try:
            port = lines.get(timeout=60)
            assert port is not None, "Editor exited before control startup"
            request_id = 0

            def rpc(method, params=None, error=None):
                nonlocal request_id
                request_id += 1
                response = exchange(port, {"jsonrpc": "2.0", "id": request_id, "method": method,
                                           "params": params or {}, "token": token})
                assert response["id"] == request_id, response
                if error is not None:
                    assert response["error"]["code"] == error, response
                    return
                assert "error" not in response, response
                return response["result"]

            windows = WindowsControls(process) if sys.platform == "win32" else None

            def focus():
                if windows is not None:
                    return windows.focus()
                window = subprocess.check_output(["xdotool", "search", "--onlyvisible", "--pid",
                    str(process.pid), "--name", "^Forge CAD Remote "], text=True).splitlines()[0]
                subprocess.run(["xdotool", "windowraise", window, "windowfocus", window], check=True)
                return window

            def click(name):
                if windows is not None:
                    windows.click(rpc, name, timeout=20)
                else:
                    click_control(rpc, focus(), name, timeout=20)

            def source(value):
                old = rpc("editor.get_source")
                return rpc("editor.set_source", {"source": value, "expected_revision": old["revision"],
                                                "replace_dirty": True})["revision"]

            def connect():
                desktop = cad("document.revision")
                expected = {"document_id": desktop["document_id"],
                            "revision": str(desktop["revision"])}
                before = rpc("connection.status")
                # Every fixture reconnect follows a desktop switch or a
                # failed/unbound Run. An old connected token cannot prove it.
                assert before["state"] != "connected" or before["document"] != expected, before
                click("connection.connect")
                ready = wait(lambda: rpc("connection.status"),
                             lambda v: v["state"] == "connected" and v["document"] == expected, 90)
                assert ready["mode"] == "wasm-preview", ready
                assert {v["id"]: v for v in rpc("app.commands")}["editor.set_source"]["enabled"]
                assert cad("document.revision")["revision"] == desktop["revision"]
                assert cad("document.revision")["document_id"] == desktop["document_id"]

            def run(expected):
                click("build.start")
                busy = wait(lambda: rpc("build.status"), lambda v: v["state"] == "running", 15)
                frame = rpc("ui.state")["frame"]
                # A subsequent actual frame is observable even during a worker operation.
                wait(lambda: rpc("ui.state"), lambda v: v["frame"] > frame, 10)
                result = wait(lambda: rpc("build.status"), lambda v: v["state"] != "running")
                assert result["job_id"] == busy["job_id"] and result["state"] == expected, result
                return rpc("ui.state")

            wait(lambda: rpc("ui.state"), lambda v: v["frame"] > 0)
            assert rpc("connection.status")["mode"] == "native"
            rpc("execution.set_mode", {"mode": "wasm-preview"}, error=-32000)
            click("execution.set_mode")
            click("ui.execution_mode.wasm-preview")
            wait(lambda: rpc("connection.status"), lambda v: v["mode"] == "wasm-preview")
            connect()
            box = "from forge import Box\nprint('generic-editor-output')\nmodel = Box(60,40,10,name='FixtureBody')\n"
            revision = source(box)
            commands = {v["id"]: v for v in rpc("app.commands")}
            assert commands["build.start"]["enabled"] and not commands["build.start"]["remote"]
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
            assert retained["runtime"]["dispatched"] == retained["runtime"]["delivered"] == 2
            assert retained["runtime"]["request_bytes"] > 0 and retained["runtime"]["response_bytes"] > 0
            assert retained["runtime"]["events_dropped"] == 0 and retained["runtime"]["sink_failed"] is False
            assert "generic-editor-output" in retained["output"]
            assert retained["current_revision"] is True
            assert retained["measurement"]["state"] == "available"
            assert abs(retained["measurement"]["measurement"]["bodies"][0]["volume_mm3"] - 24000) < .001
            published = cad("document.revision")
            assert published["document_id"] != original["document_id"]
            geometry = execute("inspect.measure")
            assert geometry["body_count"] == 1
            assert abs(geometry["bodies"][0]["volume_mm3"] - 24000) < .001

            execute("document.activate", {"document_id": original["document_id"]})
            assert cad("document.revision")["revision"] == original["revision"]
            assert execute("inspect.measure") == original_geometry
            connect()
            source("from _forge_host import call\ncall('document.open','{}')\n")
            tabs = execute("document.list")
            failed = run("unknown_or_failed")
            assert failed["run_history"]["selected"]["measurement"]["state"] == "unavailable"
            assert failed["run_history"]["selected"]["runtime"]["status"] == "denied"
            assert failed["run_history"]["selected"]["runtime"]["delivered"] == 0
            assert "command.denied" in failed["communication"]
            assert "private stage discarded" in failed["communication"]
            assert execute("document.list") == tabs
            assert execute("inspect.measure") == original_geometry
            connect()
            source("from forge import Box\nmodel = Box(17,21,3,name='RecoveredBody')\n")
            recovered = run("success")
            assert recovered["run_history"]["selected"]["runtime"]["status"] == "completed"
            assert abs(execute("inspect.measure")["bodies"][0]["volume_mm3"] - 1071) < .001
            # The same editor, actual catalog source, and read-only parameter observation.
            catalog_path = Path(__file__).resolve().parents[1] / "fixtures/catalog/simple-box/model.py"
            exact = catalog_path.read_bytes()
            catalog = exact.decode("utf-8")
            assert catalog.count("height_mm = 10.0") == 1
            catalog_results = []
            for height, authored in [(10, catalog), (15, catalog.replace("height_mm = 10.0", "height_mm = 15.0"))]:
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
                for rows in (observed["parameters"], retained_catalog["parameters"]["parameters"]):
                    user = {r["name"]: r for r in rows if r["source"] == "user"}
                    assert set(user) == set(expected_values), user
                    for name, value in expected_values.items():
                        assert user[name]["unit"] == "mm"
                        assert float(user[name]["expression"]) == value
                assert observed["parameter_pending"] is None
                geometry_catalog = execute("inspect.measure")
                body = geometry_catalog["bodies"][0]
                assert geometry_catalog["body_count"] == 1 and body["closed"]
                assert abs(body["volume_mm3"] - 40 * 30 * height) < .001
                for actual, expected in zip(body["bbox"]["min"] + body["bbox"]["max"], [-20,-15,0,20,15,height]):
                    assert abs(actual - expected) < .00001
                catalog_results.append({"height_mm": height, "geometry": geometry_catalog, "retained": retained_catalog})
            assert catalog_path.read_bytes() == exact
            # Actual CSG source, same generic editor and independent catalog reference.
            csg_path = Path(__file__).resolve().parents[1] / "fixtures/catalog/csg-cube"
            csg_exact = (csg_path / "model.py").read_bytes()
            csg_source = csg_exact.decode("utf-8")
            assert csg_source.count("size_mm = 50") == 1
            baseline = json.loads((csg_path / "measurements.json").read_bytes())
            edited = json.loads((csg_path / "parameter-verification.json").read_bytes())
            assert edited["before_geometry"] == baseline
            csg_results = []

            def restore_original():
                execute("document.activate", {"document_id": original["document_id"]})
                assert cad("document.revision")["revision"] == original["revision"]
                assert execute("inspect.measure") == original_geometry
                connect()

            def csg_run(size, reference):
                restore_original()
                source(csg_source if size == 50 else csg_source.replace("size_mm = 50", "size_mm = 60"))
                rpc("build.start", error=-32000)
                observed = run("success")
                retained_csg = observed["run_history"]["selected"]
                assert retained_csg["runtime"]["status"] == "completed"
                assert retained_csg["runtime"]["delivered"] == 8
                assert retained_csg["runtime"]["events_dropped"] == 0
                assert retained_csg["current_revision"] is True
                assert retained_csg["parameters"]["state"] == "available"
                for rows in (observed["parameters"], retained_csg["parameters"]["parameters"]):
                    user = {r["name"]: r for r in rows if r["source"] == "user"}
                    assert set(user) == {"size_mm"}, user
                    assert user["size_mm"]["unit"] == "mm"
                    assert float(user["size_mm"]["expression"]) == size
                assert observed["parameter_pending"] is None
                geometry_csg = execute("inspect.measure")
                assert cad("document.revision")["document_id"] != original["document_id"]
                assert geometry_csg["bodies"][0]["name"] == "CsgCube"
                retained_measurement = retained_csg["measurement"]["measurement"]
                assert retained_measurement["bodies"][0]["body_id"] == "body-1"
                assert "name" not in retained_measurement["bodies"][0]
                for geometry in (geometry_csg, retained_measurement):
                    assert geometry["body_count"] == 1
                    body = geometry["bodies"][0]
                    assert body["closed"]
                    assert abs(body["volume_mm3"] - reference["volume_mm3"]) < .01
                    assert len(body["bbox"]["min"]) == len(body["bbox"]["max"]) == 3
                    for actual, expected in zip(body["bbox"]["min"] + body["bbox"]["max"],
                                                reference["minimum"] + reference["maximum"]):
                        assert abs(actual - expected) < .00001
                rows = execute("parameters.list", {"filter": "all"})["parameters"]
                user = [r for r in rows if r["source"] == "user"]
                assert len(user) == 1 and user[0]["name"] == "size_mm"
                assert len(user[0]["used_by"]) == 10
                for command in ("parameters.add", "solid.sphere", "solid.box", "solid.cylinder",
                                "solid.combine", "inspect.measure", "run.completed"):
                    assert command in observed["communication"]
                csg_results.append({"size_mm": size, "geometry": geometry_csg, "retained": retained_csg})

            csg_run(50, baseline[0])
            csg_run(60, edited["edits"][0]["after_geometry"][0])
            restore_original()
            source("from _forge_host import call\n"
                   "call('solid.sphere','{\"radius\":10,\"center\":[0,0,0],\"body_name\":\"Body\",\"operation\":\"new\"}')\n"
                   "call('solid.box','{\"length\":10,\"width\":10,\"height\":10,\"center\":[0,0,0],\"targets\":[\"Foreign\"],\"operation\":\"intersect\"}')\n")
            tabs = execute("document.list")
            denied = run("unknown_or_failed")
            assert denied["run_history"]["selected"]["runtime"]["status"] == "denied"
            assert denied["run_history"]["selected"]["runtime"]["delivered"] == 1
            assert denied["run_history"]["selected"]["measurement"]["state"] == "unavailable"
            assert execute("document.list") == tabs
            assert execute("inspect.measure") == original_geometry
            csg_run(50, baseline[0])
            assert (csg_path / "model.py").read_bytes() == csg_exact
            execute("document.activate", {"document_id": original["document_id"]})
            assert cad("document.revision")["revision"] == original["revision"]
            assert execute("inspect.measure") == original_geometry
            extra_cases = []
            if windows is not None:
                # A genuine local close request while the private CSG job is active
                # must prevent publication, not authorize a retry or native fallback.
                restore_original()
                source(csg_source)
                handle = windows.focus()
                tabs = execute("document.list")
                click("build.start")
                busy = wait(lambda: rpc("build.status"), lambda v: v["state"] == "running", 15)
                windows.close(handle, process.pid)
                wait(lambda: rpc("ui.state"), lambda v: v["close_prompt"] is True)
                cancelled = wait(lambda: rpc("build.status"), lambda v: v["state"] != "running")
                assert cancelled["job_id"] == busy["job_id"] and cancelled["state"] == "unknown_or_failed"
                assert execute("document.list") == tabs
                assert cad("document.revision")["revision"] == original["revision"]
                assert execute("inspect.measure") == original_geometry
                click("ui.close_cancel")
                wait(lambda: rpc("ui.state"), lambda v: v["close_prompt"] is False)
                csg_run(50, baseline[0])
                extra_cases = ["local-close-cancelled-publication", "local-close-recovery"]
            focus()
            ticket = rpc("ui.screenshot")
            capture = wait(lambda: rpc("ui.screenshot_status", {"capture_id": ticket["capture_id"]}),
                           lambda v: v["state"] != "running", 25)
            assert capture["state"] == "success", capture
            Path("build/wasm-editor.png").write_bytes(base64.b64decode(capture["image"]["base64"], validate=True))
            report.write_text(json.dumps({"result": "passed", "cases": [
                "local-box", "remote-denied", "unsupported-no-publication", "local-recovery",
                "local-catalog-box", "local-catalog-height-variant", "local-csg-original",
                "local-csg-size-variant", "local-csg-foreign-target", "local-csg-recovery"] + extra_cases,
                "catalog": catalog_results, "csg": csg_results,
                "source_revision": revision, "original_geometry": original_geometry,
                "published_geometry": geometry, "retained": retained,
                "recovery": recovered["run_history"]["selected"]}, indent=2))
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=10)
