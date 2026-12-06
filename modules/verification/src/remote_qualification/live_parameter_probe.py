"""Trusted direct host experiment on a newly generated disposable parameter_box."""

import math
from collections.abc import Callable


def qualify(
    cad: Callable[..., dict], refresh: Callable[[], None] | None = None
) -> dict:
    """Qualify live parameter editing and document state through the native CAD interface."""

    def execute(command, params=None):
        return cad("engine.execute", {"command": command, "params": params or {}})

    initial = cad("document.revision")
    identity = initial["document_id"]

    def observe():
        before = cad("document.revision")
        table = execute("parameters.list", {"filter": "all"})
        measure = execute("inspect.measure")
        after = cad("document.revision")
        assert before == after and after["document_id"] == identity
        assert measure["body_count"] == 1 and len(measure["bodies"]) == 1
        assert measure["bodies"][0]["closed"] is True
        return {
            "binding": after,
            "rows": {r["name"]: r for r in table["parameters"]},
            "volume_mm3": measure["bodies"][0]["volume_mm3"],
        }

    def verify(state, width, wall, volume):
        rows = state["rows"]
        assert rows["width_mm"]["display_value"] == width
        assert rows["wall_mm"]["display_value"] == wall
        # Forge inlines derived expressions; native model inputs are d1/d2/d3,
        # not a fabricated user parameter named inner_mm.
        assert {name for name, row in rows.items() if row["source"] == "user"} == {
            "width_mm",
            "wall_mm",
            "height_mm",
            "scale_ratio",
        }
        assert rows["d1"]["display_value"] == width - 2 * wall
        assert rows["d2"]["display_value"] == width - wall
        assert rows["d3"]["display_value"] == 10
        assert {"d1", "d2"} <= set(rows["width_mm"]["used_by"])
        assert {"d1", "d2"} <= set(rows["wall_mm"]["used_by"])
        assert math.isclose(state["volume_mm3"], volume, rel_tol=0, abs_tol=0.001), (
            state
        )

    before = observe()
    verify(before, 60, 3, 30780)
    change = execute("parameters.change", {"changes": {"width_mm": "80"}})
    assert change["errors"] == [], change
    literal = observe()
    verify(literal, 80, 3, 56980)
    assert literal["binding"]["revision"] != before["binding"]["revision"]
    for name in ("d1", "d2", "d3"):
        assert literal["rows"][name]["expression"] == before["rows"][name]["expression"]
    formula_result = execute(
        "parameters.change", {"changes": {"wall_mm": "width_mm / 10"}}
    )
    assert formula_result["errors"] == [], formula_result
    formula = observe()
    verify(formula, 80, 8, 46080)
    assert formula["rows"]["wall_mm"]["expression"].replace(" ", "") == "width_mm/10"
    assert formula["rows"]["wall_mm"]["uses"] == ["width_mm"]
    assert "wall_mm" in formula["rows"]["width_mm"]["used_by"]
    assert formula["binding"]["revision"] != literal["binding"]["revision"]
    if refresh is not None:
        refresh(formula)
    # Record actual rejection semantics rather than assuming any invalid edit
    # rolls back. The target is disposable; never enable a production path on
    # the basis of an observed failure alone.
    failures = []
    for expression in ("missing_probe_parameter / 2", "-1"):
        try:
            result = execute("parameters.change", {"changes": {"width_mm": expression}})
            rejected = bool(result.get("errors") or result.get("error"))
        except AssertionError:
            rejected = True
        try:
            observed = observe()
            unchanged = observed["rows"] == formula["rows"] and math.isclose(
                observed["volume_mm3"], formula["volume_mm3"], abs_tol=0.001, rel_tol=0
            )
        except (AssertionError, KeyError, TypeError):
            observed = None
            unchanged = False
        failures.append(
            {
                "expression": expression,
                "rejected": rejected,
                "unchanged": unchanged,
                "observed": observed,
            }
        )
        if not unchanged:
            break
    return {
        "before": before,
        "literal": literal,
        "formula": formula,
        "invalid_edits": failures,
        "same_document": True,
        "scope": "disposable direct desktop control; no Remote commit",
    }
