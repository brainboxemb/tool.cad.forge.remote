"""Timing evidence remains readable without becoming an alternative CI gate."""
import tempfile
from pathlib import Path
import unittest

from buildctl.ci_summary import duration, read_json, render


class SummaryTests(unittest.TestCase):
    def test_build_and_native_timing(self):
        report = {"profile": "assistant-preview", "platform": "Linux", "result": "passed",
                  "actions": [{"name": "desktop-native", "seconds": 43.7, "result": "passed"},
                              {"name": "runtime", "seconds": 60, "result": "passed"}]}
        setup = {"result": "passed", "seconds": 12.6, "requested_packages": 7, "missing_packages": 2}
        native = {"workers": 3, "case_wall_seconds": 43.7, "case_sum_seconds": 125,
                  "cases": {"box": {"result": "passed"}, "bracket": {"result": "failed"}}}
        text = render(report, setup, native, "fast")
        self.assertIn("assistant-preview", text)
        self.assertIn("12.6s", text)
        self.assertIn("Cases passed: 1/2", text)
        self.assertIn("Recorded build actions", text)
        self.assertIn("1m 43.7s", text)

    def test_partial_failed_evidence_and_untrusted_labels(self):
        text = render({"profile": "<script>", "actions": [{"name": "raw|data", "seconds": -1,
                         "result": "failed", "error": "private source"}]}, {}, {}, "fast")
        self.assertIn("not-recorded", text)
        self.assertIn("failed", text)
        self.assertNotIn("<script>", text)
        self.assertNotIn("raw|data", text)
        self.assertNotIn("private source", text)
        self.assertEqual(duration(float("nan")), "—")
        self.assertEqual(duration(True), "—")
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "report.json"
            self.assertEqual(read_json(path), {})
            path.write_text("invalid", encoding="utf-8")
            self.assertEqual(read_json(path), {})
