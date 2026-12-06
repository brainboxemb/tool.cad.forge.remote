"""Fast check that the independent flange geometry contract remains consistent."""

import math
import unittest

from remote_qualification.flange_geometry import load_contract


class FlangeContractTests(unittest.TestCase):
    def test_exact_contract_formula_for_all_states(self):
        contract = load_contract()
        values = {name: row["value"] for name, row in contract["parameters"].items()}
        self.assertEqual(len(values), 8)
        self.assertEqual(len(contract["edits"]), 8)
        for state in [contract, *contract["edits"]]:
            if "name" in state:
                values[state["name"]] = state["value"]
            f = values["flange_diameter_mm"] / 2
            h = values["hub_diameter_mm"] / 2
            b = values["bore_diameter_mm"] / 2
            r = values["bolt_diameter_mm"] / 2
            t = values["flange_thickness_mm"]
            ht = values["hub_height_mm"]
            n = values["bolt_count"]
            expected = math.pi * (
                (f * f - b * b - n * r * r) * t + (h * h - b * b) * ht
            )
            (body,) = state["bodies"]
            self.assertAlmostEqual(body["volume_mm3"], expected, places=7)
            self.assertEqual(body["minimum"], [-f, -f, 0])
            self.assertEqual(body["maximum"], [f, f, t + ht])
            self.assertEqual(len(state["holes"]["centers"]), n)
            self.assertEqual(len(state["cylindrical_walls"]), n + 3)
