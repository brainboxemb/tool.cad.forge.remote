"""Pure regressions for the independent Text2D acceptance oracle, not CAD evidence."""

import copy
import unittest

from remote_qualification.text_geometry import area, verify_geometry, volume


class TextGeometryTests(unittest.TestCase):
    def test_exact_font_area_counter_and_height(self):
        for cut in (False, True):
            with self.subTest(cut=cut):
                measured = {
                    "body_count": 1,
                    "bodies": [
                        {
                            "name": "Plate",
                            "closed": True,
                            "volume_mm3": volume(6, cut=cut),
                        }
                    ],
                }
                sketch = {
                    "links": [
                        {
                            "kind": "text",
                            "source": {
                                "font": "DejaVu Sans Bold",
                                "height": 6,
                                "at": [-10, -3],
                            },
                        }
                    ],
                    "profiles": [
                        {
                            "curves": [1],
                            "holes": [],
                            "area_mm2": 10,
                            "centroid_sketch": [-10, -3],
                        },
                        {
                            "curves": [2],
                            "holes": [[3]],
                            "area_mm2": area(6) - 10,
                        },
                        {"curves": [3], "holes": [], "centroid_sketch": [-5, -3]},
                    ],
                }
                pick = {
                    "hits": [
                        {"point": [-10, -3, 4 if cut else 6]},
                        {"point": [-5, -3, 5]},
                    ]
                }

                def query(commands):
                    name, _ = commands[0]
                    return [sketch if name == "sketch.inspect" else pick]

                verify_geometry(measured, query, 6, -10, cut=cut)
                for bad in (
                    dict(measured, body_count=2),
                    dict(measured, bodies=[dict(measured["bodies"][0], closed=False)]),
                    dict(measured, bodies=[dict(measured["bodies"][0], volume_mm3=24000)]),
                ):
                    with self.assertRaises(AssertionError):
                        verify_geometry(bad, query, 6, -10, cut=cut)
                source = sketch["links"][0]["source"]
                source["font"] = "Other Font"
                with self.assertRaises(AssertionError):
                    verify_geometry(measured, query, 6, -10, cut=cut)
                source["font"] = "DejaVu Sans Bold"
                original = copy.deepcopy(sketch["profiles"])
                sketch["profiles"][1]["area_mm2"] += 1
                with self.assertRaises(AssertionError):
                    verify_geometry(measured, query, 6, -10, cut=cut)
                sketch["profiles"] = original
                pick["hits"][1]["point"][2] = 4 if cut else 6
                with self.assertRaises(AssertionError):
                    verify_geometry(measured, query, 6, -10, cut=cut)
                pick["hits"][1]["point"][2] = 5
                verify_geometry(measured, query, 6, -10, cut=cut)

    def test_scaled_height_uses_independent_reference_area(self):
        self.assertAlmostEqual(area(8), 55.0062859392)
        self.assertAlmostEqual(volume(8, cut=True), 23944.9937140608)
