"""Independent saved-design checks for the exact upstream Step0062 flange contract."""

import json
import math
from collections.abc import Callable
from pathlib import Path

from .paths import FIXTURES

CONTRACT = FIXTURES / "models/bolted_flange.expected.json"


def load_contract() -> dict:
    """Load the independent analytic flange qualification contract."""
    return json.loads(CONTRACT.read_text(encoding="utf-8"))


def verify_geometry(
    native_commands: Callable[..., list[dict]],
    cli: Path,
    design: Path,
    expected: dict,
    values: dict,
    contract: dict,
) -> dict:
    """Check the measured flange and parameter values against the independent contract."""
    tol = contract["tolerance_mm"]
    volume_tol = contract["tolerance_mm3"]
    (measured,) = native_commands(cli, design, [("inspect.measure", {})])
    assert measured["body_count"] == 1 and len(measured["bodies"]) == 1, measured
    body = measured["bodies"][0]
    (wanted,) = expected["bodies"]
    assert body["closed"] is True and wanted["closed"] is True, body
    for actual, target in (
        (body["bbox"]["min"], wanted["minimum"]),
        (body["bbox"]["max"], wanted["maximum"]),
    ):
        assert _near(actual, target, tol), (actual, target)
    assert math.isclose(
        body["volume_mm3"], wanted["volume_mm3"], rel_tol=0, abs_tol=volume_tol
    ), (body, wanted)
    faces, table = native_commands(
        cli,
        design,
        [
            ("model.faces", {"body": body["name"]}),
            ("parameters.list", {"filter": "user"}),
        ],
    )
    rows = table["parameters"]
    assert len(rows) == len(values) and {row["name"] for row in rows} == set(values), (
        table
    )
    for row in rows:
        name = row["name"]
        assert row["unit"] == contract["parameters"][name]["unit"], row
        assert math.isclose(
            row["display_value"], values[name], rel_tol=0, abs_tol=tol
        ), row
    observed = []
    rays = []
    for wall in expected["cylindrical_walls"]:
        radius = wall["radius_mm"]
        center = wall["center_mm"]
        low, high = wall["z_interval_mm"]
        matching = [
            face
            for face in faces["faces"]
            if face.get("cylinder")
            and math.isclose(face["cylinder"]["radius"], radius, rel_tol=0, abs_tol=tol)
            and _near(face["cylinder"]["origin"][:2], center, tol)
            and _near([abs(x) for x in face["cylinder"]["axis"]], [0, 0, 1], tol)
        ]
        area = sum(face["area"] for face in matching)
        assert area > 0 and math.isclose(
            area, 2 * math.pi * radius * (high - low), rel_tol=0, abs_tol=volume_tol
        ), (wall, matching)
        axial = sum(face["area"] * face["centroid"][2] for face in matching) / area
        assert math.isclose(axial, (low + high) / 2, rel_tol=0, abs_tol=tol), (
            wall,
            axial,
        )
        observed.append(
            {
                "radius_mm": radius,
                "center_mm": center,
                "area_mm2": area,
                "axial_center_mm": axial,
                "face_count": len(matching),
            }
        )
        if wall.get("through", False):
            x, y = center
            rays.extend(
                [
                    {"origin": [x, y, high + 1], "dir": [0, 0, -1]},
                    {"origin": [x, y, low - 1], "dir": [0, 0, 1]},
                ]
            )
    assert rays, "Flange contract must verify actual through holes"
    (hits,) = native_commands(
        cli,
        design,
        [("view.pick", {"rays": rays, "bodies": [body["name"]], "clouds": False})],
    )
    assert (
        hits["frame"] == "rays"
        and not hits.get("warnings")
        and hits["hits"] == [None] * len(rays)
    ), hits
    return {
        "measure": measured,
        "parameters": table,
        "walls": observed,
        "through_rays": len(rays),
    }


def verify_trace(trace: list[str], contract: dict) -> dict:
    """Check the flange native operation counts."""
    expected = dict(
        contract["native_commands"], **{"solid.align": 1, "solid.combine": 1}
    )
    observed = {
        name: sum(line == f"→ tools/call execute {name}" for line in trace)
        for name in expected
    }
    assert observed == expected, (observed, expected, trace)
    return observed


def verify_staged_edits(
    native_commands: Callable[..., list[dict]],
    parameter_stage: Callable[..., dict],
    remote: Path,
    cli: Path,
    root: Path,
    design: Path,
) -> dict:
    """Qualify staged flange edits against the independent contract."""
    contract = load_contract()
    initial = {name: row["value"] for name, row in contract["parameters"].items()}
    values = dict(initial)
    original = design.read_bytes()
    before = verify_geometry(native_commands, cli, design, contract, values, contract)
    edits = []
    previous = design
    current = before
    for index, edit in enumerate(contract["edits"]):
        name, value = edit["name"], edit["value"]
        snapshot = previous.read_bytes()
        dest = root / f"flange-edit-{index + 1:02d}"
        reply = parameter_stage(
            remote, cli, previous, current["parameters"], dest, {name: value}
        )
        assert reply["ok"] is True and reply["result"]["change"]["errors"] == [], reply
        values[name] = value
        current = verify_geometry(
            native_commands, cli, dest / "edited.sc", edit, values, contract
        )
        assert previous.read_bytes() == snapshot and design.read_bytes() == original
        edits.append(
            {
                "name": name,
                "value": value,
                "geometry": current,
                "source_preserved": True,
            }
        )
        previous = dest / "edited.sc"
    # A batch edit is a separate consumer proof, not an assumption that sequential
    # native upstream edits imply atomic batch behavior.
    changes = {name: value for name, value in values.items() if value != initial[name]}
    assert len(changes) == len(contract["edits"]) == 8, changes
    dest = root / "flange-batch-edit"
    reply = parameter_stage(remote, cli, design, before["parameters"], dest, changes)
    assert reply["ok"] is True and reply["result"]["change"]["errors"] == [], reply
    batch = verify_geometry(
        native_commands,
        cli,
        dest / "edited.sc",
        contract["edits"][-1],
        values,
        contract,
    )
    assert design.read_bytes() == original
    verify_geometry(native_commands, cli, design, contract, initial, contract)
    return {
        "before": before,
        "sequential": edits,
        "batch": batch,
        "changes": changes,
        "source_preserved": True,
    }


def _near(actual, expected, tolerance):
    return len(actual) == len(expected) and all(
        math.isclose(a, b, rel_tol=0, abs_tol=tolerance)
        for a, b in zip(actual, expected)
    )
