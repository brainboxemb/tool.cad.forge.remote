"""Check independent geometry acceptance rejects false-positive evidence."""

import copy
import unittest

from remote_qualification.s103_geometry import boss_volume, verify_geometry


def body(lower, upper, volume, name="Box"):
    return {
        "bbox": {"min": list(lower), "max": list(upper)},
        "closed": True,
        "volume_mm3": volume,
        "name": name,
    }


class Step0103GeometryTests(unittest.TestCase):
    def test_linked_assembly_rejects_wrong_positions_and_ownership(self):
        measured = {
            "body_count": 2,
            "bodies": [
                body((-30, -20, -5), (30, 20, 5), 24000),
                body((50, -20, -5), (110, 20, 5), 24000),
            ],
        }
        tree = {
            "components": [
                {
                    "id": 1,
                    "name": "Frame",
                    "parent": 0,
                    "bodies": [],
                    "occurrences": [{"id": 2, "grounded": False}],
                },
                {
                    "id": 3,
                    "name": "Plate",
                    "parent": 1,
                    "bodies": ["Box"],
                    "occurrences": [
                        {"id": 4, "parent": 1, "component": 3, "grounded": False},
                        {"id": 6, "parent": 1, "component": 3, "grounded": False},
                    ],
                },
            ],
        }
        verify_geometry("assembly_decorator", measured, lambda _: [tree])
        bad = copy.deepcopy(measured)
        bad["bodies"][1]["bbox"]["min"][0] += 1
        with self.assertRaises(AssertionError):
            verify_geometry("assembly_decorator", bad, lambda _: [tree])
        tree["components"][1]["occurrences"][1]["component"] = 7
        with self.assertRaises(AssertionError):
            verify_geometry("assembly_decorator", measured, lambda _: [tree])

    def test_tapered_box_checks_top_face(self):
        measured = {
            "body_count": 1,
            "bodies": [
                body((-30, -20, 0), (30, 20, 10), 12000 + 5 * (2400 - 500 + 100 / 3))
            ],
        }
        faces = {
            "faces": [{"plane_normal": [0, 0, 1], "point": [0, 0, 10], "area": 1500}]
        }
        verify_geometry("tapered_box", measured, lambda _: [faces])
        faces["faces"][0]["area"] = 1510
        with self.assertRaises(AssertionError):
            verify_geometry("tapered_box", measured, lambda _: [faces])

    def test_boss_rejects_stale_geometry_after_edit(self):
        measured = {
            "body_count": 1,
            "bodies": [body((-25, -20, 0), (25, 20, 16), boss_volume(8), "Plate")],
        }
        verify_geometry("native_boss", measured, None)
        with self.assertRaises(AssertionError):
            verify_geometry("native_boss", measured, None, height=10)
        measured["bodies"][0]["bbox"]["max"][2] = 18
        with self.assertRaises(AssertionError):
            verify_geometry("native_boss", measured, None, height=10)
        measured["bodies"][0]["volume_mm3"] = boss_volume(10)
        verify_geometry("native_boss", measured, None, height=10)
