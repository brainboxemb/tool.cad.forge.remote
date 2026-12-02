"""Qualify the exact embedded runtime executable against independent native geometry."""
import hashlib
import json
import math
import struct
from pathlib import Path
import subprocess
import sys
import tempfile

from solidcraft_host import executable


def worker(remote, cli, source, workspace):
    request = json.dumps({"cli": str(cli), "source": source, "workspace": str(workspace)})
    run = subprocess.run([str(remote), "--native-worker"], input=request, capture_output=True,
                         encoding="utf-8", timeout=140, check=True)
    try:
        return json.loads(run.stdout)
    except ValueError as exc:
        raise AssertionError(f"Worker did not return JSON: {run.stdout!r}; {run.stderr!r}") from exc


def native_commands(cli, design, commands):
    """Reopen the saved design in a fresh SolidCraft process; no Forge-side measurement."""
    # Windows temp roots can use DOS aliases. Resolve the actual saved file for
    # the independent CLI, but keep the original workspace in the worker request.
    design = design.resolve(strict=True)
    messages = [
        {"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-06-18","capabilities":{},
            "clientInfo":{"name":"native-worker-ci","version":"1"}}},
        {"jsonrpc":"2.0","method":"notifications/initialized"},
    ]
    for request_id, (command, params) in enumerate(commands, 2):
        messages.append({"jsonrpc":"2.0","id":request_id,"method":"tools/call","params":{
            "name":"execute","arguments":{"command":command,"params":params}}})
    args = [str(cli), "mcp", "--headless", "--structured", "--all-tools", "--in", str(design),
            "--allow-path", str(design.parent)]
    run = subprocess.run(args, input="".join(json.dumps(m)+"\n" for m in messages),
                         capture_output=True, encoding="utf-8", timeout=60, check=True)
    replies = [json.loads(line) for line in run.stdout.splitlines() if line.strip()]
    results = []
    for request_id in range(2, 2 + len(commands)):
        matching = [r for r in replies if r.get("id") == request_id]
        assert len(matching) == 1, (replies, run.stderr)
        reply = matching[0]["result"]
        assert not reply.get("isError"), reply
        result = (reply["structuredContent"]["result"] if "structuredContent" in reply
                  else json.loads(reply["content"][0]["text"]))
        results.append(result)
    return results


def check_volumes(actual, expected):
    actual, expected = sorted(actual), sorted(expected)
    assert len(actual) == len(expected), (actual, expected)
    assert all(math.isclose(a, b, rel_tol=1e-6, abs_tol=.001)
               for a, b in zip(actual, expected)), (actual, expected)


def check_measure(native, expected):
    assert native["body_count"] == len(expected), native
    assert len(native["bodies"]) == len(expected), native
    assert all(body["closed"] for body in native["bodies"]), native
    check_volumes([body["volume_mm3"] for body in native["bodies"]], expected)


def main():
    remote = Path(sys.argv[1]).resolve()
    cli = executable(Path(sys.argv[2]), "solidcraft-cli")
    fixtures = Path(__file__).parent / "fixtures" / "models"
    plate_area = 100 * 60 - (4 - math.pi) * 2**2 - 4 * math.pi * 4**2
    cases = {
        "box": ("from forge import Box\nprint('hello from model')\nmodel = Box(20,10,5)\n", [1000]),
        "parametric_box": ((fixtures / "parameter_box.py").read_text(encoding="utf-8"), [30780]),
        "sketch_plate": ((fixtures / "parameter_plate.py").read_text(encoding="utf-8"),
                         [24000 - 160 * math.pi]),
        "component": ((fixtures / "component_context.py").read_text(encoding="utf-8"),
                      [1000, 500 * math.pi, 24000]),
        "slot_straight": ((fixtures / "center_point_slot.py").read_text(encoding="utf-8"),
                          [80 * 80 * 5 - (20 * 8 + math.pi * 4**2) * 5]),
        "slot_arc_center": ((fixtures / "arc_center_slot.py").read_text(encoding="utf-8"),
                            [80 * 80 * 5 - (20 * math.radians(120) * 6 + math.pi * 3**2) * 5]),
        "slot_arc_three_point": ((fixtures / "arc_three_point_slot.py").read_text(encoding="utf-8"),
                                 [80 * 80 * 5 - (20 * math.pi * 6 + math.pi * 3**2) * 5]),
        "consumer_plate": ((fixtures / "consumer_plate.py").read_text(encoding="utf-8"), [plate_area * 10]),
        "hole_face": ((fixtures / "hole_face.py").read_text(encoding="utf-8"), [24000 - math.pi * 3**2 * 10]),
        "face_through": ((fixtures / "face_through.py").read_text(encoding="utf-8"), [24000 - math.pi * 4**2 * 10]),
    }
    negative = {
        "invalid_dimension": ("from forge import Box\nmodel = Box(0,10,5)\n", "INVALID_DIMENSION"),
        "syntax_error": ("from forge import Box\nmodel = Box(\n", "MODEL_SYNTAX_ERROR"),
    }
    evidence = {"binary_sha256": hashlib.sha256(remote.read_bytes()).hexdigest(),
                "cases": {}, "result": "failed"}
    report = Path("native-headless-evidence.json")
    failures = []
    try:
        if sys.platform == "win32" and remote.name.lower() == "forge-cad-remote.exe":
            binary = remote.read_bytes()
            assert binary[:2] == b"MZ"
            offset = struct.unpack_from("<I", binary, 0x3c)[0]
            assert binary[offset:offset+4] == b"PE\0\0"
            subsystem = struct.unpack_from("<H", binary, offset + 24 + 68)[0]
            evidence["windows_subsystem"] = subsystem
            assert subsystem == 2, "Desktop executable must use Windows GUI subsystem"
        with tempfile.TemporaryDirectory(prefix="native-worker-ci-") as directory:
            root = Path(directory)
            evidence["workspace_input"] = str(root)
            evidence["workspace_resolved"] = str(root.resolve(strict=True))
            for name, (source, volumes) in cases.items():
                workspace = root / name
                workspace.mkdir()
                entry = {"expected_volumes_mm3":volumes, "result":"failed"}
                evidence["cases"][name] = entry
                try:
                    reply = worker(remote, cli, source, workspace)
                    entry["worker"] = reply
                    assert reply["ok"] is True, reply
                    assert reply["result"]["native_calls"] > 0, reply
                    trace = reply["communication"]
                    assert isinstance(trace, list) and 0 < len(trace) <= 200, trace
                    assert any("Staging MCP" in line for line in trace), trace
                    assert any("tools/call save" in line and "ok" in line for line in trace), trace
                    if name == "box":
                        assert "hello from model" in reply["result"]["log"]["text"], reply
                    check_volumes(reply["result"]["volumes_mm3"], volumes)
                    design = workspace / "model.sc"
                    assert design.is_file()
                    entry["design_sha256"] = hashlib.sha256(design.read_bytes()).hexdigest()
                    commands = [("inspect.measure", {})]
                    if name == "parametric_box":
                        commands += [("parameters.list", {"filter":"user"}),
                                     ("parameters.change", {"name":"width_mm","expression":80}),
                                     ("inspect.measure", {})]
                    if name == "consumer_plate":
                        commands += [("parameters.list", {"filter":"user"}),
                                     ("model.faces", {}),
                                     ("parameters.change", {"changes":{"thickness_mm":12,
                                         "hole_spacing_x_mm":60,"hole_spacing_y_mm":40}}),
                                     ("inspect.measure", {}), ("model.faces", {}),
                                     ("parameters.list", {"filter":"user"})]
                    results = native_commands(cli, design, commands)
                    entry["independent_measure"] = results[0]
                    check_measure(results[0], volumes)
                    if name == "parametric_box":
                        entry["parameter_snapshot"] = results[1]
                        assert any(row["name"] == "width_mm" and row["display_value"] == 60
                                   for row in results[1]["parameters"]), results[1]
                        entry["parameter_change"] = results[2]
                        entry["after_change_measure"] = results[3]
                        assert not results[2]["errors"] and results[2]["recomputed"] >= 1, results[2]
                        check_measure(results[3], [74 * 77 * 10])
                    if name == "consumer_plate":
                        entry["parameter_snapshot"] = results[1]
                        entry["parameter_change"] = results[3]
                        assert not results[3]["errors"], results[3]
                        check_measure(results[4], [plate_area * 12])
                        def centers(faces):
                            return {tuple(round(v,6) for v in f["cylinder"]["origin"][:2])
                                    for f in faces["faces"] if f.get("cylinder") and
                                    math.isclose(f["cylinder"]["radius"],4,abs_tol=1e-6)}
                        assert centers(results[2]) == {(x,y) for x in (-35,35) for y in (-15,15)}
                        assert centers(results[5]) == {(x,y) for x in (-30,30) for y in (-20,20)}
                        table = {row["name"]:row["display_value"] for row in results[6]["parameters"]}
                        assert table == {"length_mm":100,"width_mm":60,"thickness_mm":12,
                                         "fillet_mm":2,"hole_diameter_mm":8,
                                         "hole_spacing_x_mm":60,"hole_spacing_y_mm":40}, table
                        entry["after_change_measure"] = results[4]
                        entry["edited_parameter_snapshot"] = results[6]
                        entry["edited_hole_centers"] = sorted(centers(results[5]))
                    entry["result"] = "passed"
                except Exception as exc:
                    entry["error"] = str(exc)
                    print(f"{name}: {exc}", flush=True)
                    failures.append(name)
                finally:
                    report.write_text(json.dumps(evidence, indent=2), encoding="utf-8")
                print(name, entry["result"], flush=True)
            for name, (source, code) in negative.items():
                workspace = root / name
                workspace.mkdir()
                entry = {"expected_code":code, "result":"failed"}
                evidence["cases"][name] = entry
                try:
                    reply = worker(remote, cli, source, workspace)
                    entry["worker"] = reply
                    assert reply["ok"] is False, reply
                    assert isinstance(reply["error"], dict), reply
                    assert reply["error"]["code"] == code, reply
                    assert isinstance(reply["communication"], list)
                    assert not any("tools/call save" in line for line in reply["communication"])
                    assert not (workspace / "model.sc").exists(), reply
                    entry["result"] = "passed"
                except Exception as exc:
                    entry["error"] = str(exc)
                    print(f"{name}: {exc}", flush=True)
                    failures.append(name)
                finally:
                    report.write_text(json.dumps(evidence, indent=2), encoding="utf-8")
                print(name, entry["result"], flush=True)
        assert not failures, f"Native cases failed: {failures}; see {report}"
        evidence["result"] = "passed"
    finally:
        report.write_text(json.dumps(evidence, indent=2), encoding="utf-8")


if __name__ == "__main__":
    main()
