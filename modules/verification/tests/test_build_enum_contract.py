import math
import unittest

from remote_qualification.enum_geometry import FIXTURE, sources, volume


class EnumContractTests(unittest.TestCase):
    def test_exact_source_and_variants(self):
        variants = sources()
        self.assertEqual(set(variants), {"fillet", "chamfer", "sharp"})
        self.assertEqual(variants["chamfer"], FIXTURE.read_text(encoding="utf-8"))
        self.assertEqual(
            len({text.rpartition("\nmodel = ")[0] for text in variants.values()}), 1
        )
        for text in variants.values():
            compile(text, "<fixture>", "exec")

    def test_analytic_geometry(self):
        self.assertEqual(volume("sharp"), 28800)
        self.assertEqual(volume("chamfer"), 28416)
        self.assertAlmostEqual(volume("fillet"), 28800 - 768 * (1 - math.pi / 4))
        for variant in ("fillet", "chamfer"):
            self.assertLess(volume(variant, 5), volume(variant, 4))
