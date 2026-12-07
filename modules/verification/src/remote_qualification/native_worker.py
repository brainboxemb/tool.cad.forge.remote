"""Qualify the exact embedded runtime executable against independent native geometry."""

import argparse
import hashlib
import json
import math
import shutil
import struct
import subprocess
import sys
import tempfile
import time
from collections.abc import Sequence
from functools import partial
from pathlib import Path

from buildctl.solidcraft_host import executable

from . import enum_geometry, flange_geometry, s103_geometry, text_geometry
from .native_schedule import run_cases
from .paths import FIXTURES


def worker(remote: Path, cli: Path, source: str, workspace: Path) -> dict:
    """Execute a model in the native worker and return its recorded result."""
    request = json.dumps(
        {"cli": str(cli), "source": source, "workspace": str(workspace)}
    )
    run = subprocess.run(
        [str(remote), "--native-worker"],
        input=request,
        capture_output=True,
        encoding="utf-8",
        timeout=140,
        check=True,
    )
    try:
        return json.loads(run.stdout)
    except ValueError as exc:
        raise AssertionError(
            f"Worker did not return JSON: {run.stdout!r}; {run.stderr!r}"
        ) from exc


def parameter_stage(
    remote: Path, cli: Path, source: Path, table: dict, workspace: Path, changes: dict
) -> dict:
    """Exercise parameter staging in an isolated workspace."""
    workspace.mkdir()
    shutil.copyfile(source, workspace / "source.sc")
    request = {
        "operation": "parameter_edit",
        "cli": str(cli),
        "workspace": str(workspace),
        "binding": {
            "source_tab": 1,
            "source_revision": 3,
            "document_id": "generated",
            "document_revision": "8",
        },
        "parameters": table["parameters"],
        "changes": changes,
    }
    run = subprocess.run(
        [str(remote), "--native-worker"],
        input=json.dumps(request),
        capture_output=True,
        encoding="utf-8",
        timeout=140,
        check=True,
    )
    return json.loads(run.stdout)


def native_commands(
    cli: Path, design: Path, commands: list[tuple[str, dict]]
) -> list[dict]:
    """Reopen the saved design in a fresh SolidCraft process; no Forge-side measurement."""
    # Windows temp roots can use DOS aliases. Resolve the actual saved file for
    # the independent CLI, but keep the original workspace in the worker request.
    design = design.resolve(strict=True)
    messages = [
        {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "native-worker-ci", "version": "1"},
            },
        },
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
    ]
    for request_id, (command, params) in enumerate(commands, 2):
        messages.append(
            {
                "jsonrpc": "2.0",
                "id": request_id,
                "method": "tools/call",
                "params": {
                    "name": "execute",
                    "arguments": {"command": command, "params": params},
                },
            }
        )
    args = [
        str(cli),
        "mcp",
        "--headless",
        "--structured",
        "--all-tools",
        "--in",
        str(design),
        "--allow-path",
        str(design.parent),
    ]
    run = subprocess.run(
        args,
        input="".join(json.dumps(m) + "\n" for m in messages),
        capture_output=True,
        encoding="utf-8",
        timeout=60,
        check=True,
    )
    replies = [json.loads(line) for line in run.stdout.splitlines() if line.strip()]
    results = []
    for request_id in range(2, 2 + len(commands)):
        matching = [r for r in replies if r.get("id") == request_id]
        assert len(matching) == 1, (replies, run.stderr)
        reply = matching[0]["result"]
        assert not reply.get("isError"), reply
        result = (
            reply["structuredContent"]["result"]
            if "structuredContent" in reply
            else json.loads(reply["content"][0]["text"])
        )
        results.append(result)
    return results


def check_volumes(actual: Sequence[float], expected: Sequence[float]) -> None:
    """Compare measured and independently expected solid volumes."""
    actual, expected = sorted(actual), sorted(expected)
    assert len(actual) == len(expected), (actual, expected)
    assert all(
        math.isclose(a, b, rel_tol=1e-6, abs_tol=0.001)
        for a, b in zip(actual, expected)
    ), (actual, expected)


def check_measure(native: dict, expected: list[float]) -> None:
    """Check the measured bodies against the expected body inventory."""
    assert native["body_count"] == len(expected), native
    assert len(native["bodies"]) == len(expected), native
    assert all(body["closed"] for body in native["bodies"]), native
    check_volumes([body["volume_mm3"] for body in native["bodies"]], expected)


def bracket_volume(
    length: float, height: float, width: float, thickness: float, diameter: float
) -> float:
    """Calculate the analytic reference volume for the bracket."""
    section = thickness * (length + height - thickness) - 4 * (1 - math.pi / 4)
    return section * width - 2 * math.pi * (diameter / 2) ** 2 * thickness


def check_consumer_geometry(cli: Path, design: Path, name: str, values: dict) -> dict:
    """Check saved native consumer geometry against independent formulas."""
    (measured,) = native_commands(cli, design, [("inspect.measure", {})])
    assert measured["body_count"] == 1 and len(measured["bodies"]) == 1, measured
    body = measured["bodies"][0]["name"]
    faces, table = native_commands(
        cli,
        design,
        [
            ("model.faces", {"body": body}),
            ("parameters.list", {"filter": "user"}),
        ],
    )
    if name == "consumer_plate":
        thickness, sx, sy = (
            values[k]
            for k in ("thickness_mm", "hole_spacing_x_mm", "hole_spacing_y_mm")
        )
        area = 100 * 60 - (4 - math.pi) * 2**2 - 4 * math.pi * 4**2
        expected, lower, upper = area * thickness, (-50, -30, 0), (50, 30, thickness)
        centers = {(x, y) for x in (-sx / 2, sx / 2) for y in (-sy / 2, sy / 2)}
        radius = 4
    else:
        length, height, width, thickness, diameter = (
            values[k]
            for k in (
                "length_mm",
                "height_mm",
                "width_mm",
                "thickness_mm",
                "hole_diameter_mm",
            )
        )
        expected = bracket_volume(length, height, width, thickness, diameter)
        lower, upper = (0, -width, -height), (length, 0, 0)
        centers, radius = {(25, -15), (25, -45)}, diameter / 2
    check_measure(measured, [expected])
    bbox = measured["bodies"][0]["bbox"]
    for actual, expected_corner in ((bbox["min"], lower), (bbox["max"], upper)):
        assert len(actual) == 3 and all(
            math.isclose(a, b, abs_tol=1e-6) for a, b in zip(actual, expected_corner)
        ), bbox
    observed = {
        tuple(round(v, 6) for v in face["cylinder"]["origin"][:2])
        for face in faces["faces"]
        if face.get("cylinder")
        and math.isclose(face["cylinder"]["radius"], radius, abs_tol=1e-6)
    }
    assert observed == centers, (observed, centers)
    assert {
        row["name"]: row["display_value"] for row in table["parameters"]
    } == values, table
    assert all(row["unit"] == "mm" for row in table["parameters"]), table
    return {"measure": measured, "parameters": table, "hole_centers": sorted(observed)}


def check_consumer_edits(
    remote: Path, cli: Path, root: Path, design: Path, name: str
) -> dict:
    """Qualify consumer-model parameter edits and rollback."""
    if name == "consumer_plate":
        values = {
            "length_mm": 100,
            "width_mm": 60,
            "thickness_mm": 10,
            "fillet_mm": 2,
            "hole_diameter_mm": 8,
            "hole_spacing_x_mm": 70,
            "hole_spacing_y_mm": 30,
        }
        changes = {"thickness_mm": 12, "hole_spacing_x_mm": 60, "hole_spacing_y_mm": 40}
    else:
        values = {
            "length_mm": 40,
            "height_mm": 30,
            "width_mm": 60,
            "thickness_mm": 6,
            "fillet_mm": 2,
            "hole_diameter_mm": 8,
        }
        changes = {
            "length_mm": 45,
            "width_mm": 70,
            "thickness_mm": 8,
            "hole_diameter_mm": 10,
        }
    original = design.read_bytes()
    before = check_consumer_geometry(cli, design, name, values)
    dest = root / (name + "-parameter-edit")
    reply = parameter_stage(remote, cli, design, before["parameters"], dest, changes)
    assert reply["ok"] is True, reply
    assert reply["result"]["change"]["errors"] == [], reply
    after = check_consumer_geometry(
        cli, dest / "edited.sc", name, dict(values, **changes)
    )
    check_measure(
        reply["result"]["measure"], [after["measure"]["bodies"][0]["volume_mm3"]]
    )
    assert design.read_bytes() == original
    check_consumer_geometry(cli, design, name, values)
    return {
        "before": before,
        "after": after,
        "source_preserved": True,
        "changes": changes,
    }


def check_body_pattern(native: dict, kind: str) -> list[tuple]:
    """Check the independent expected native body pattern."""
    count = 8 if kind == "shape_pattern_rectangular" else 4
    check_measure(native, [240] * count)
    centers = {
        tuple(
            round((lo + hi) / 2, 6)
            for lo, hi in zip(body["bbox"]["min"], body["bbox"]["max"])
        )
        for body in native["bodies"]
    }
    if kind == "shape_pattern_linear":
        expected = {(i * 30, 0, 0) for i in range(4)}
    elif kind == "shape_pattern_rectangular":
        expected = {(i * 30, j * 20, 0) for i in range(4) for j in range(2)}
    else:
        expected = {(30, 0, 0), (0, 30, 0), (-30, 0, 0), (0, -30, 0)}
    assert centers == expected, (centers, expected)
    return sorted(centers)


def check_vent_geometry(cli: Path, design: Path, values: dict) -> dict:
    """Check the measured vent plate against its analytic reference."""
    (measured,) = native_commands(cli, design, [("inspect.measure", {})])
    (
        height,
        columns,
        rows,
        pitch_x,
        pitch_y,
        vent_length,
        vent_width,
        offset_x,
        offset_y,
    ) = (
        values[k]
        for k in (
            "thickness_mm",
            "columns_count",
            "rows_count",
            "pitch_x_mm",
            "pitch_y_mm",
            "vent_length_mm",
            "vent_width_mm",
            "offset_x_mm",
            "offset_y_mm",
        )
    )
    area = 120 * 80 - (4 - math.pi) * 8**2 - columns * rows * vent_length * vent_width
    check_measure(measured, [area * height])
    body = measured["bodies"][0]
    for actual, expected in (
        (body["bbox"]["min"], (0, 0, 0)),
        (body["bbox"]["max"], (120, 80, height)),
    ):
        assert len(actual) == 3 and all(
            math.isclose(a, b, abs_tol=1e-6) for a, b in zip(actual, expected)
        ), body
    faces, table = native_commands(
        cli,
        design,
        [
            ("model.faces", {"body": body["name"]}),
            ("parameters.list", {"filter": "user"}),
        ],
    )
    xs, ys = [], []
    for face in faces["faces"]:
        normal = face.get("plane_normal")
        if normal is None:
            continue
        x, y, _ = face["point"]
        if math.isclose(abs(normal[0]), 1, abs_tol=1e-6) and 1 < x < 119:
            xs.append(round(x, 6))
        if math.isclose(abs(normal[1]), 1, abs_tol=1e-6) and 1 < y < 79:
            ys.append(round(y, 6))
    expected_x = {
        offset_x + i * pitch_x + side
        for i in range(columns)
        for side in (-vent_length / 2, vent_length / 2)
    }
    expected_y = {
        offset_y + i * pitch_y + side
        for i in range(rows)
        for side in (-vent_width / 2, vent_width / 2)
    }
    assert set(xs) == expected_x and len(xs) == 2 * columns * rows, (xs, expected_x)
    assert set(ys) == expected_y and len(ys) == 2 * columns * rows, (ys, expected_y)
    assert {
        row["name"]: row["display_value"] for row in table["parameters"]
    } == values, table
    assert all(
        row["unit"] == "mm"
        for row in table["parameters"]
        if row["name"].endswith("_mm")
    ), table
    return {
        "measure": measured,
        "parameters": table,
        "vent_walls": {"x": sorted(xs), "y": sorted(ys)},
    }


def check_vent_edits(remote: Path, cli: Path, root: Path, design: Path) -> dict:
    """Qualify staged vent plate edits against the independent reference."""
    values = {
        "length_mm": 120,
        "width_mm": 80,
        "thickness_mm": 4,
        "fillet_mm": 8,
        "vent_length_mm": 6,
        "vent_width_mm": 14,
        "offset_x_mm": 21,
        "offset_y_mm": 19,
        "columns_count": 6,
        "rows_count": 3,
        "pitch_x_mm": 16,
        "pitch_y_mm": 22,
    }
    changes = {
        "columns_count": 5,
        "rows_count": 2,
        "pitch_x_mm": 18,
        "thickness_mm": 6,
        "vent_length_mm": 8,
        "vent_width_mm": 12,
        "offset_x_mm": 23,
        "offset_y_mm": 21,
    }
    original = design.read_bytes()
    before = check_vent_geometry(cli, design, values)
    dest = root / "direct-vent-parameter-edit"
    reply = parameter_stage(remote, cli, design, before["parameters"], dest, changes)
    assert reply["ok"] is True, reply
    assert reply["result"]["change"]["errors"] == [], reply
    after = check_vent_geometry(cli, dest / "edited.sc", dict(values, **changes))
    check_measure(
        reply["result"]["measure"], [after["measure"]["bodies"][0]["volume_mm3"]]
    )
    assert design.read_bytes() == original
    check_vent_geometry(cli, design, values)
    return {
        "before": before,
        "after": after,
        "changes": changes,
        "source_preserved": True,
    }


def positive_case(
    remote: Path,
    cli: Path,
    flange_contract: dict,
    name: str,
    source: str,
    volumes: list[float],
    root: Path,
) -> dict:
    """Run a positive model case and qualify the saved native design."""
    workspace = root / "build"
    entry = {"expected_volumes_mm3": volumes, "result": "failed"}
    try:
        workspace.mkdir()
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
            commands += [
                ("parameters.list", {"filter": "user"}),
                ("parameters.change", {"name": "width_mm", "expression": 80}),
                ("inspect.measure", {}),
            ]
        results = native_commands(cli, design, commands)
        entry["independent_measure"] = results[0]
        check_measure(results[0], volumes)
        if name == "parametric_box":
            entry["parameter_snapshot"] = results[1]
            assert any(
                row["name"] == "width_mm" and row["display_value"] == 60
                for row in results[1]["parameters"]
            ), results[1]
            entry["parameter_change"] = results[2]
            entry["after_change_measure"] = results[3]
            assert not results[2]["errors"] and results[2]["recomputed"] >= 1, results[
                2
            ]
            check_measure(results[3], [74 * 77 * 10])
            original = design.read_bytes()
            valid = root / "parameter-stage-valid"
            changed = parameter_stage(
                remote, cli, design, results[1], valid, {"width_mm": 80}
            )
            assert changed["ok"] is True, changed
            check_measure(changed["result"]["measure"], [74 * 77 * 10])
            check_measure(
                native_commands(cli, valid / "edited.sc", [("inspect.measure", {})])[0],
                [74 * 77 * 10],
            )
            assert design.read_bytes() == original
            for case, values in [
                ("derived", {"inner_mm": 80}),
                ("invalid", {"height_mm": 0}),
            ]:
                dest = root / ("parameter-stage-" + case)
                refused = parameter_stage(remote, cli, design, results[1], dest, values)
                assert refused["ok"] is False, refused
                assert not (dest / "edited.sc").exists()
                assert design.read_bytes() == original
            entry["staged_parameter_edit"] = changed["result"]
            entry["staged_parameter_refusals"] = ["derived", "invalid"]

        if name in ("consumer_plate", "consumer_bracket"):
            entry["staged_consumer_edit"] = check_consumer_edits(
                remote, cli, root, design, name
            )
        if name.startswith("shape_pattern_"):
            entry["pattern_centers"] = check_body_pattern(results[0], name)
        if name == "direct_vent_pattern":
            entry["staged_vent_edit"] = check_vent_edits(remote, cli, root, design)
        if name == "bolted_flange":
            entry["native_command_counts"] = flange_geometry.verify_trace(
                trace, flange_contract
            )
            entry["staged_flange_edits"] = flange_geometry.verify_staged_edits(
                native_commands, parameter_stage, remote, cli, root, design
            )
        if name.startswith("component_enum_"):
            variant = name.removeprefix("component_enum_")
            entry["enum_trace"] = enum_geometry.verify_trace(trace, variant)
            entry["enum_geometry"] = enum_geometry.verify_staged_edit(
                native_commands, parameter_stage, remote, cli, root, design, variant
            )
        if name in ("assembly_decorator", "tapered_box", "native_boss"):
            entry["s103_geometry"] = s103_geometry.verify_geometry(
                name,
                results[0],
                lambda commands: native_commands(cli, design, commands),
            )
        if name == "native_boss":
            assert trace.count("→ tools/call execute plastic.boss") == 1, trace
            entry["staged_boss_edit"] = s103_geometry.verify_boss_edit(
                native_commands, parameter_stage, remote, cli, root, design
            )
        if name in ("text2d_raised", "text2d_recessed"):
            entry["staged_text_edit"] = text_geometry.verify_staged_edit(
                native_commands,
                parameter_stage,
                remote,
                cli,
                root,
                design,
                cut=name == "text2d_recessed",
            )
        entry["result"] = "passed"
    except Exception as exc:
        entry["error"] = str(exc)
    return entry


def negative_case(
    remote: Path, cli: Path, name: str, source: str, code: str, root: Path
) -> dict:
    """Run a rejected model case and verify its failure evidence."""
    workspace = root / "build"
    entry = {"expected_code": code, "result": "failed"}
    try:
        workspace.mkdir()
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
    return entry


def main() -> None:
    """Dispatch the independent native CAD qualification cases."""
    parser = argparse.ArgumentParser()
    parser.add_argument("remote", type=Path)
    parser.add_argument("host", type=Path)
    parser.add_argument("--jobs", type=int, choices=range(1, 5), default=1)
    args = parser.parse_args()
    remote = args.remote.resolve()
    cli = executable(args.host, "solidcraft-cli")
    fixtures = FIXTURES / "models"
    plate_area = 100 * 60 - (4 - math.pi) * 2**2 - 4 * math.pi * 4**2
    flange_contract = flange_geometry.load_contract()
    cases = {
        "box": (
            "from cbpf import Box\nprint('hello from model')\nmodel = Box(20,10,5)\n",
            [1000],
        ),
        "parametric_box": (
            (fixtures / "parameter_box.py").read_text(encoding="utf-8"),
            [30780],
        ),
        "sketch_plate": (
            (fixtures / "parameter_plate.py").read_text(encoding="utf-8"),
            [24000 - 160 * math.pi],
        ),
        "component": (
            (fixtures / "component_context.py").read_text(encoding="utf-8"),
            [1000, 500 * math.pi, 24000],
        ),
        "slot_straight": (
            (fixtures / "center_point_slot.py").read_text(encoding="utf-8"),
            [80 * 80 * 5 - (20 * 8 + math.pi * 4**2) * 5],
        ),
        "slot_arc_center": (
            (fixtures / "arc_center_slot.py").read_text(encoding="utf-8"),
            [80 * 80 * 5 - (20 * math.radians(120) * 6 + math.pi * 3**2) * 5],
        ),
        "slot_arc_three_point": (
            (fixtures / "arc_three_point_slot.py").read_text(encoding="utf-8"),
            [80 * 80 * 5 - (20 * math.pi * 6 + math.pi * 3**2) * 5],
        ),
        "consumer_plate": (
            (fixtures / "consumer_plate.py").read_text(encoding="utf-8"),
            [plate_area * 10],
        ),
        "hole_face": (
            (fixtures / "hole_face.py").read_text(encoding="utf-8"),
            [24000 - math.pi * 3**2 * 10],
        ),
        "face_through": (
            (fixtures / "face_through.py").read_text(encoding="utf-8"),
            [24000 - math.pi * 4**2 * 10],
        ),
        "consumer_bracket": (
            (fixtures / "consumer_bracket.py").read_text(encoding="utf-8"),
            [bracket_volume(40, 30, 60, 6, 8)],
        ),
        "shape_pattern_linear": (
            (fixtures / "shape_pattern_linear.py").read_text(encoding="utf-8"),
            [240] * 4,
        ),
        "shape_pattern_rectangular": (
            (fixtures / "shape_pattern_rectangular.py").read_text(encoding="utf-8"),
            [240] * 8,
        ),
        "shape_pattern_circular": (
            (fixtures / "shape_pattern_circular.py").read_text(encoding="utf-8"),
            [240] * 4,
        ),
        "direct_vent_pattern": (
            (fixtures / "direct_vent_pattern.py").read_text(encoding="utf-8"),
            [(120 * 80 - (4 - math.pi) * 8**2 - 18 * 6 * 14) * 4],
        ),
        "bolted_flange": (
            (fixtures / "bolted_flange.py").read_text(encoding="utf-8"),
            [flange_contract["bodies"][0]["volume_mm3"]],
        ),
    }
    cases.update(
        {
            f"component_enum_{variant}": (source, [enum_geometry.volume(variant)])
            for variant, source in enum_geometry.sources().items()
        }
    )
    cases.update(
        {
            "assembly_decorator": (
                (fixtures / "assembly_decorator.py").read_text(encoding="utf-8"),
                [24000, 24000],
            ),
            "tapered_box": (
                (fixtures / "tapered_box.py").read_text(encoding="utf-8"),
                [12000 + 5 * (2400 - 500 + 100 / 3)],
            ),
            "native_boss": (
                (fixtures / "native_boss.py").read_text(encoding="utf-8"),
                [s103_geometry.boss_volume(8)],
            ),
            "text2d_raised": (
                (fixtures / "text2d_raised.py").read_text(encoding="utf-8"),
                [text_geometry.volume(6, cut=False)],
            ),
            "text2d_recessed": (
                (fixtures / "text2d_recessed.py").read_text(encoding="utf-8"),
                [text_geometry.volume(6, cut=True)],
            ),
        }
    )
    negative = {
        "invalid_dimension": (
            "from cbpf import Box\nmodel = Box(0,10,5)\n",
            "INVALID_DIMENSION",
        ),
        "syntax_error": ("from cbpf import Box\nmodel = Box(\n", "MODEL_SYNTAX_ERROR"),
    }
    evidence = {
        "binary_sha256": hashlib.sha256(remote.read_bytes()).hexdigest(),
        "cases": {},
        "result": "failed",
    }
    report = Path("native-headless-evidence.json")
    failures = []
    try:
        if sys.platform == "win32" and remote.name.lower() == "forge-cad-remote.exe":
            binary = remote.read_bytes()
            assert binary[:2] == b"MZ"
            offset = struct.unpack_from("<I", binary, 0x3C)[0]
            assert binary[offset : offset + 4] == b"PE\0\0"
            subsystem = struct.unpack_from("<H", binary, offset + 24 + 68)[0]
            evidence["windows_subsystem"] = subsystem
            assert subsystem == 2, "Desktop executable must use Windows GUI subsystem"
        with tempfile.TemporaryDirectory(prefix="native-worker-ci-") as directory:
            root = Path(directory)
            evidence["workspace_input"] = str(root)
            evidence["workspace_resolved"] = str(root.resolve(strict=True))
            tasks = {
                name: partial(
                    positive_case, remote, cli, flange_contract, name, source, volumes
                )
                for name, (source, volumes) in cases.items()
            }
            tasks.update(
                {
                    name: partial(negative_case, remote, cli, name, source, code)
                    for name, (source, code) in negative.items()
                }
            )
            # Long independent cases go first to reduce the final serial tail.
            heavy = (
                "bolted_flange",
                "direct_vent_pattern",
                "consumer_bracket",
                "consumer_plate",
                "parametric_box",
                "text2d_raised",
                "text2d_recessed",
            )
            order = [*heavy, *(name for name in tasks if name not in heavy)]
            started = time.monotonic()
            evidence["workers"] = args.jobs
            for name, entry in run_cases(
                root, [(name, tasks[name]) for name in order], args.jobs
            ):
                evidence["cases"][name] = entry
                if entry["result"] != "passed":
                    failures.append(name)
                    print(f"{name}: {entry.get('error', 'failed')}", flush=True)
                print(name, entry["result"], f"({entry['seconds']:.2f}s)", flush=True)
                # Only the owner writes the combined report.
                report.write_text(json.dumps(evidence, indent=2), encoding="utf-8")
            evidence["case_wall_seconds"] = round(time.monotonic() - started, 3)
            evidence["case_sum_seconds"] = round(
                sum(row["seconds"] for row in evidence["cases"].values()), 3
            )
            assert set(evidence["cases"]) == set(tasks), (
                "Incomplete native qualification"
            )
            evidence["cases"] = {name: evidence["cases"][name] for name in tasks}
        assert not failures, f"Native cases failed: {failures}; see {report}"
        evidence["result"] = "passed"
    finally:
        report.write_text(json.dumps(evidence, indent=2), encoding="utf-8")


if __name__ == "__main__":
    main()
