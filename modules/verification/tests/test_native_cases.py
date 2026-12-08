"""Inventory acceptance is independent of the runtime and CAD executable."""

import math
import unittest

from remote_qualification import enum_geometry, flange_geometry
from remote_qualification.native_cases import (
    REQUIRED_NATIVE_CASES,
    load_cases,
    verify_inventory,
)
from remote_qualification.paths import FIXTURES


class NativeCasesTests(unittest.TestCase):
    def test_exact_case_order_and_fixture_sources(self):
        positive, negative = load_cases(flange_geometry.load_contract())
        files = {
            "parametric_box": "parameter_box",
            "sketch_plate": "parameter_plate",
            "component": "component_context",
            "slot_straight": "center_point_slot",
            "slot_arc_center": "arc_center_slot",
            "slot_arc_three_point": "arc_three_point_slot",
            "consumer_plate": "consumer_plate",
            "hole_face": "hole_face",
            "face_through": "face_through",
            "consumer_bracket": "consumer_bracket",
            "shape_pattern_linear": "shape_pattern_linear",
            "shape_pattern_rectangular": "shape_pattern_rectangular",
            "shape_pattern_circular": "shape_pattern_circular",
            "direct_vent_pattern": "direct_vent_pattern",
            "bolted_flange": "bolted_flange",
            "assembly_decorator": "assembly_decorator",
            "tapered_box": "tapered_box",
            "native_boss": "native_boss",
        }
        self.assertEqual(
            list(positive),
            [
                "box",
                *list(files)[:15],
                "component_enum_fillet",
                "component_enum_chamfer",
                "component_enum_sharp",
                *list(files)[15:],
            ],
        )
        self.assertEqual(list(negative), ["invalid_dimension", "syntax_error"])
        self.assertEqual(len(REQUIRED_NATIVE_CASES), 24)
        for name, file in files.items():
            self.assertEqual(
                positive[name][0],
                (FIXTURES / "models" / f"{file}.py").read_text(encoding="utf-8"),
            )
        for variant, source in enum_geometry.sources().items():
            self.assertEqual(positive[f"component_enum_{variant}"][0], source)
        self.assertEqual(
            positive["box"],
            (
                "from cbpf import Box\nprint('hello from model')\nmodel = Box(20,10,5)\n",
                [1000],
            ),
        )
        self.assertEqual(positive["parametric_box"][1], [30780])
        self.assertEqual(positive["component"][1], [1000, 500 * math.pi, 24000])
        self.assertEqual(positive["shape_pattern_rectangular"][1], [240] * 8)
        self.assertEqual(positive["assembly_decorator"][1], [24000, 24000])
        self.assertEqual(negative["invalid_dimension"][1], "INVALID_DIMENSION")
        self.assertEqual(negative["syntax_error"][1], "MODEL_SYNTAX_ERROR")

    def test_missing_extra_overlapping_or_wrong_category_rejected(self):
        positive, negative = load_cases(flange_geometry.load_contract())
        verify_inventory(positive, negative)
        for cases, errors in (
            ({k: v for k, v in positive.items() if k != "native_boss"}, negative),
            (dict(positive, extra=("source", [1])), negative),
            (dict(positive, syntax_error=("source", [1])), negative),
            (positive, {}),
            (positive, dict(negative, box=("source", "error"))),
        ):
            with self.subTest(cases=list(cases), errors=list(errors)):
                with self.assertRaises(ValueError):
                    verify_inventory(cases, errors)
