"""Independent saved-design checks for the exact upstream Step0063 Enum fixture."""

import math
from collections.abc import Callable
from pathlib import Path

from .paths import FIXTURES

FIXTURE = FIXTURES / "models/component_enum.py"


def sources() -> dict[str, str]:
    """Return the exact fixture and its independent enum variants."""
    exact = FIXTURE.read_text(encoding="utf-8")
    prefix, separator, final = exact.rpartition("\nmodel = ")
    if (
        not separator
        or final.strip() != "CornerBracket(inner_corner_type=CornerType.CHAMFER)"
    ):
        raise ValueError("Unexpected frozen Enum constructor")
    return {
        "fillet": prefix + "\nmodel = CornerBracket()\n",
        "chamfer": exact,
        "sharp": prefix
        + "\nmodel = CornerBracket(inner_corner_type=CornerType.SHARP)\n",
    }


def volume(variant: str, size: float = 4) -> float:
    """Calculate the expected analytic volume for the selected enum variant."""
    removed = {
        "fillet": 4 * (1 - math.pi / 4) * size**2 * 12,
        "chamfer": 4 * size**2 * 12 / 2,
        "sharp": 0,
    }[variant]
    return 60 * 40 * 12 - removed


def verify_geometry(
    native_commands: Callable[..., list[dict]],
    cli: Path,
    design: Path,
    variant: str,
    size: float = 4,
) -> dict:
    """Check actual native geometry and the parameter table for an enum variant."""
    measured, table = native_commands(
        cli, design, [("inspect.measure", {}), ("parameters.list", {"filter": "user"})]
    )
    assert measured["body_count"] == 1 and len(measured["bodies"]) == 1, measured
    body = measured["bodies"][0]
    assert body["closed"] is True, body
    for actual, wanted in (
        (body["bbox"]["min"], [-30, -20, -6]),
        (body["bbox"]["max"], [30, 20, 6]),
    ):
        assert len(actual) == 3 and all(
            math.isclose(a, b, abs_tol=1e-6, rel_tol=0) for a, b in zip(actual, wanted)
        ), body
    assert math.isclose(
        body["volume_mm3"], volume(variant, size), rel_tol=0, abs_tol=0.001
    ), body
    rows = table["parameters"]
    if variant == "sharp":
        assert rows == [], table
    else:
        assert len(rows) == 1, table
        (row,) = rows
        assert row["name"] == "inner_corner_size_mm" and row["unit"] == "mm", row
        assert math.isclose(row["display_value"], size, abs_tol=1e-6, rel_tol=0), row
    return {"measure": measured, "parameters": table}


def verify_trace(trace: list[str], variant: str) -> list[str]:
    """Check the emitted native operations against the selected variant."""
    actual = [
        name
        for line in trace
        for name in ("fillet", "chamfer")
        if line == f"→ tools/call execute solid.{name}"
    ]
    assert actual == ([] if variant == "sharp" else [variant]), actual
    return actual


def verify_staged_edit(
    native_commands: Callable[..., list[dict]],
    parameter_stage: Callable[..., dict],
    remote: Path,
    cli: Path,
    root: Path,
    design: Path,
    variant: str,
) -> dict:
    """Verify that a staged enum edit preserves the original document."""
    original = design.read_bytes()
    before = verify_geometry(native_commands, cli, design, variant)
    if variant == "sharp":
        return {"before": before, "no_numeric_parameter": True}
    dest = root / f"component-enum-{variant}-edit"
    reply = parameter_stage(
        remote, cli, design, before["parameters"], dest, {"inner_corner_size_mm": 5}
    )
    assert reply["ok"] is True and reply["result"]["change"]["errors"] == [], reply
    after = verify_geometry(native_commands, cli, dest / "edited.sc", variant, 5)
    assert design.read_bytes() == original
    verify_geometry(native_commands, cli, design, variant)
    return {"before": before, "after": after, "source_preserved": True}
