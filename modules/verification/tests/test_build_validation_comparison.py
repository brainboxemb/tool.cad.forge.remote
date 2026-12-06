"""Controlled comparison evidence must never combine different guest identities."""

import copy
import unittest

from buildctl.validation_comparison import ORDER, summarize
from buildctl.validation_package import CASES


class ComparisonTests(unittest.TestCase):
    def setUp(self):
        self.identity = {"guest_sha256": "a" * 64}
        self.rows = []
        for i, adapter in enumerate(ORDER):
            row = {
                "adapter": adapter,
                "identity": self.identity.copy(),
                "result": "passed",
                "cases": sorted(CASES),
                "binary_sha256": adapter,
                "binary_bytes": 100,
                "self_test_seconds": i + 1,
                "resource_observation": {
                    "status": "sampled",
                    "complete_samples": 10,
                    "partial_samples": 0,
                    "aggregate_peak_rss_bytes": 1000 + i,
                    "max_descendants_observed": int(adapter == "paired"),
                },
            }
            if adapter == "paired":
                row.update(worker_sha256="worker", worker_bytes=20)
            else:
                row["no_sibling"] = True
            self.rows.append(row)

    def test_exact_trials_and_medians(self):
        report = summarize(self.rows, self.identity, ["lock"])
        self.assertEqual(report["metrics"]["paired"]["total_binary_bytes"], 120)
        self.assertEqual(report["metrics"]["linked"]["total_binary_bytes"], 100)
        self.assertEqual(report["metrics"]["paired"]["median_seconds"], 4)
        self.assertEqual(report["metrics"]["linked"]["median_seconds"], 3)
        self.assertEqual(report["order"], list(ORDER))

    def test_rejects_mismatched_guests_binaries_cases_or_samples(self):
        for key, value in (
            ("identity", {"guest_sha256": "different"}),
            ("binary_sha256", "changed"),
            ("cases", []),
            ("resource_observation", {"status": "unavailable"}),
        ):
            with self.subTest(key=key):
                rows = copy.deepcopy(self.rows)
                rows[0][key] = value
                with self.assertRaises(ValueError):
                    summarize(rows, self.identity, ["lock"])
        with self.assertRaises(ValueError):
            summarize(self.rows[:-1], self.identity, ["lock"])
