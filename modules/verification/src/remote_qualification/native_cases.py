"""Shared authored CAD acceptance inventory, independent of the execution route."""

import math
from collections.abc import Sequence

from . import enum_geometry, s103_geometry
from .paths import FIXTURES

REQUIRED_NATIVE_CASES = frozenset(
    {
        "box",
        "parametric_box",
        "sketch_plate",
        "component",
        "invalid_dimension",
        "syntax_error",
        "slot_straight",
        "slot_arc_center",
        "slot_arc_three_point",
        "consumer_plate",
        "consumer_bracket",
        "hole_face",
        "face_through",
        "shape_pattern_linear",
        "shape_pattern_rectangular",
        "shape_pattern_circular",
        "direct_vent_pattern",
        "bolted_flange",
        "component_enum_fillet",
        "component_enum_chamfer",
        "component_enum_sharp",
        "assembly_decorator",
        "tapered_box",
        "native_boss",
    }
)


def load_cases(
    flange_contract: dict,
) -> tuple[dict[str, tuple[str, list[float]]], dict[str, tuple[str, str]]]:
    """Load unchanged positive geometry and negative diagnostic fixtures."""
    fixtures = FIXTURES / "models"
    plate_area = 100 * 60 - (4 - math.pi) * 2**2 - 4 * math.pi * 4**2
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
        }
    )
    negative = {
        "invalid_dimension": (
            "from cbpf import Box\nmodel = Box(0,10,5)\n",
            "INVALID_DIMENSION",
        ),
        "syntax_error": ("from cbpf import Box\nmodel = Box(\n", "MODEL_SYNTAX_ERROR"),
    }
    verify_inventory(cases, negative)
    return cases, negative


# The current reviewed grant supports this exact subset only. Other cases
# remain mandatory in the native route until the common route is qualified.
NATIVE_PARITY_CASES = ["box", "invalid_dimension", "syntax_error"]


def parity_fixtures(flange_contract: dict) -> list[dict]:
    """Project exact shared source and expectations for the first parity slice."""
    positive, negative = load_cases(flange_contract)
    result = []
    for name in NATIVE_PARITY_CASES:
        if name in positive:
            source, volumes = positive[name]
            result.append(
                {"name": name, "source": source, "expected_volumes_mm3": volumes}
            )
        else:
            source, code = negative[name]
            result.append({"name": name, "source": source, "expected_code": code})
    return result


def verify_inventory(cases: dict, negative: dict) -> None:
    """Require the complete disjoint positive and negative case inventory."""
    if (
        set(negative) != {"invalid_dimension", "syntax_error"}
        or set(cases) & set(negative)
        or set(cases) | set(negative) != REQUIRED_NATIVE_CASES
    ):
        raise ValueError("Incomplete or overlapping CAD case inventory")


def bracket_volume(
    length: float, height: float, width: float, thickness: float, diameter: float
) -> float:
    """Calculate the analytic reference volume for the bracket."""
    section = thickness * (length + height - thickness) - 4 * (1 - math.pi / 4)
    return section * width - 2 * math.pi * (diameter / 2) ** 2 * thickness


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
