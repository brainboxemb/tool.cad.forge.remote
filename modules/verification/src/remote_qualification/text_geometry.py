"""Independent saved/reopened Text2D witness derived from qualified S117 oracles."""

import math
from collections.abc import Callable
from pathlib import Path


def area(height: float) -> float:
    """Reference DejaVu Sans Bold IO outline area in mm²."""
    return 30.9410358408 * (height / 6) ** 2


def volume(height: float, *, cut: bool) -> float:
    """A 60×40×10 plate with a one-mm text extrusion or recess."""
    return 24000 + (-1 if cut else 1) * area(height)


def verify_geometry(
    measured: dict, query: Callable, height: float, x: float, *, cut: bool
) -> dict:
    """Require the original font, counter, placement and independently measured solid."""
    (body,) = measured["bodies"]
    assert measured["body_count"] == 1 and body["closed"], measured
    assert body["name"] == "Plate", body
    assert math.isclose(body["volume_mm3"], volume(height, cut=cut), rel_tol=1e-6), body
    (sketch,) = query([("sketch.inspect", {"sketch": "Label"})])
    (link,) = [row for row in sketch["links"] if row["kind"] == "text"]
    source = link["source"]
    assert source["font"] == "DejaVu Sans Bold", source
    assert math.isclose(source["height"], height, abs_tol=1e-6), source
    assert all(
        math.isclose(actual, expected, abs_tol=1e-6)
        for actual, expected in zip(source["at"], (x, -3), strict=True)
    ), source
    profiles = sketch["profiles"]
    holes = {frozenset(hole) for profile in profiles for hole in profile["holes"]}
    regions = [
        profile for profile in profiles if frozenset(profile["curves"]) not in holes
    ]
    assert len(regions) == 2 and len(holes) == 1, sketch
    observed_area = sum(region["area_mm2"] for region in regions)
    assert math.isclose(observed_area, area(height), rel_tol=1e-5), sketch
    (letter,) = [region for region in regions if not region["holes"]]
    (counter,) = [
        profile for profile in profiles if frozenset(profile["curves"]) in holes
    ]
    points = [letter["centroid_sketch"], counter["centroid_sketch"]]
    (pick,) = query(
        [
            (
                "view.pick",
                {
                    "bodies": ["Plate"],
                    "clouds": False,
                    "rays": [
                        {"origin": [px, py, 20], "dir": [0, 0, -1]}
                        for px, py in points
                    ],
                },
            )
        ]
    )
    hits = pick["hits"]
    assert len(hits) == 2, pick
    assert math.isclose(hits[0]["point"][2], 4 if cut else 6, abs_tol=1e-6), pick
    assert math.isclose(hits[1]["point"][2], 5, abs_tol=1e-6), pick
    return {
        "font": source["font"],
        "height_mm": height,
        "x_mm": x,
        "area_mm2": observed_area,
        "regions": len(regions),
        "counters": len(holes),
        "hits": hits,
        "measure": measured,
    }


def verify_staged_edit(
    native_commands: Callable,
    parameter_stage: Callable,
    remote: Path,
    cli: Path,
    root: Path,
    design: Path,
    *,
    cut: bool,
) -> dict:
    """Exercise the actual private parameter worker and independent reopened copy."""
    original = design.read_bytes()
    before, table = native_commands(
        cli, design, [("inspect.measure", {}), ("parameters.list", {"filter": "user"})]
    )
    assert {row["name"]: row["display_value"] for row in table["parameters"]} == {
        "letter_height_mm": 6,
        "letter_x_mm": -10,
    }, table
    first = verify_geometry(
        before, lambda commands: native_commands(cli, design, commands), 6, -10, cut=cut
    )
    destination = root / "text-parameter-edit"
    reply = parameter_stage(
        remote,
        cli,
        design,
        table,
        destination,
        {"letter_height_mm": 8, "letter_x_mm": -5},
    )
    assert reply["ok"] is True and reply["result"]["change"]["errors"] == [], reply
    edited = destination / "edited.sc"
    (after,) = native_commands(cli, edited, [("inspect.measure", {})])
    assert reply["result"]["measure"] == after, reply
    second = verify_geometry(
        after, lambda commands: native_commands(cli, edited, commands), 8, -5, cut=cut
    )
    assert design.read_bytes() == original
    return {"before": first, "after": second, "source_preserved": True}
