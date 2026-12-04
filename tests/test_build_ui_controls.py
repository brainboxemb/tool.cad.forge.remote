import unittest
from ui_controls import control_center


class ControlGeometryTests(unittest.TestCase):
    def test_scaled_client_coordinates(self):
        rect = {"x": 20, "y": 10, "width": 40, "height": 20}
        self.assertEqual(control_center(rect, 1), (40, 20))
        self.assertEqual(control_center(rect, 1.5), (60, 30))
        self.assertEqual(control_center(rect, 2), (80, 40))

    def test_invalid_geometry_is_not_a_click(self):
        rect = {"x": 20, "y": 10, "width": 40, "height": 20}
        for scale in (0, -1, float("nan"), float("inf"), 9):
            with self.assertRaises(ValueError):
                control_center(rect, scale)
        for width in (0, -1, float("inf")):
            with self.assertRaises(ValueError):
                control_center(dict(rect, width=width), 1)
