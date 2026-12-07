"""Independent native geometry checks for selected Step0103 public features."""

import math
from collections.abc import Callable
from pathlib import Path


def boss_volume(height: float) -> float:
    """Return the analytic plate-plus-boss volume."""
    return 16000 + math.pi * (25 - 2.25) * height


def check_bounds(body: dict, lower: tuple, upper: tuple) -> None:
    """Require a closed body and its independent expected bounds."""
    assert body["closed"], body
    for actual, expected in (
        (body["bbox"]["min"], lower),
        (body["bbox"]["max"], upper),
    ):
        assert len(actual) == 3 and all(
            math.isclose(a, b, rel_tol=0, abs_tol=1e-5)
            for a, b in zip(actual, expected, strict=True)
        ), body


def verify_geometry(
    name: str, measured: dict, query: Callable | None, height: float = 8
) -> dict:
    """Verify geometry and linked occurrence ownership independently of execution."""
    bodies = measured["bodies"]
    if name == "assembly_decorator":
        assert measured["body_count"] == len(bodies) == 2, measured
        for body, x in zip(
            sorted(bodies, key=lambda row: row["bbox"]["min"][0]), (0, 80), strict=True
        ):
            check_bounds(body, (x - 30, -20, -5), (x + 30, 20, 5))
            assert math.isclose(body["volume_mm3"], 24000, abs_tol=0.001), body
        assert query is not None
        (tree,) = query([("component.list", {})])
        nodes = tree["components"]
        groups = [row for row in nodes if row["name"] == "Frame"]
        assert len(groups) == 1, tree
        (group,) = groups
        children = [row for row in nodes if row["parent"] == group["id"]]
        assert len(children) == 1 and not group["bodies"], tree
        (part,) = children
        assert group["parent"] == 0 and part["name"] == "Plate", tree
        assert len(part["bodies"]) == 1 and len(part["occurrences"]) == 2, tree
        assert len({occurrence["id"] for occurrence in part["occurrences"]}) == 2, tree
        assert all(
            occurrence["component"] == part["id"]
            and occurrence["parent"] == group["id"]
            and not occurrence["grounded"]
            for occurrence in part["occurrences"]
        ), tree
        assert len(group["occurrences"]) == 1 and all(
            not occurrence["grounded"] for occurrence in group["occurrences"]
        ), tree
        return {"component_tree": tree}
    assert measured["body_count"] == len(bodies) == 1, measured
    (body,) = bodies
    if name == "tapered_box":
        check_bounds(body, (-30, -20, 0), (30, 20, 10))
        assert query is not None
        (faces,) = query([("model.faces", {"body": body["name"]})])
        tops = [
            row
            for row in faces["faces"]
            if row.get("plane_normal") is not None
            and math.isclose(row["plane_normal"][2], 1, abs_tol=1e-6)
            and math.isclose(row["point"][2], 10, abs_tol=1e-6)
        ]
        (top,) = tops
        assert math.isclose(top["area"], 1500, rel_tol=1e-6), top
        return {"top_area_mm2": top["area"]}
    if name == "native_boss":
        check_bounds(body, (-25, -20, 0), (25, 20, 8 + height))
        assert math.isclose(body["volume_mm3"], boss_volume(height), rel_tol=1e-6), body
        return {"boss_height_mm": height}
    raise ValueError(f"Unknown Step0103 native case {name}")


def verify_boss_edit(
    native_commands: Callable,
    parameter_stage: Callable,
    remote: Path,
    cli: Path,
    root: Path,
    design: Path,
) -> dict:
    """Qualify the staged parameter change and preserve the original design bytes."""
    original = design.read_bytes()
    before, table = native_commands(
        cli, design, [("inspect.measure", {}), ("parameters.list", {"filter": "user"})]
    )
    assert {row["name"]: row["display_value"] for row in table["parameters"]} == {
        "size_mm": 8
    }, table
    verify_geometry("native_boss", before, None)
    destination = root / "boss-parameter-edit"
    reply = parameter_stage(remote, cli, design, table, destination, {"size_mm": 10})
    assert reply["ok"] is True and reply["result"]["change"]["errors"] == [], reply
    (after,) = native_commands(
        cli, destination / "edited.sc", [("inspect.measure", {})]
    )
    verify_geometry("native_boss", after, None, height=10)
    verify_geometry("native_boss", reply["result"]["measure"], None, height=10)
    assert design.read_bytes() == original
    return {"before": before, "after": after, "source_preserved": True}
