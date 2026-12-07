"""Timing evidence remains readable without becoming an alternative CI gate."""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from buildctl.ci_summary import duration, read_json, render
from buildctl.runner import Build


class SummaryTests(unittest.TestCase):
    def test_build_and_native_timing(self):
        report = {
            "profile": "assistant-preview",
            "platform": "Linux",
            "result": "passed",
            "actions": [
                {"name": "desktop-native", "seconds": 43.7, "result": "passed"},
                {"name": "runtime", "seconds": 60, "result": "passed"},
            ],
        }
        setup = {
            "result": "passed",
            "seconds": 12.6,
            "requested_packages": 7,
            "missing_packages": 2,
        }
        native = {
            "workers": 3,
            "case_wall_seconds": 43.7,
            "case_sum_seconds": 125,
            "cases": {"box": {"result": "passed"}, "bracket": {"result": "failed"}},
        }
        text = render(report, setup, native, "fast")
        self.assertIn("assistant-preview", text)
        self.assertIn("12.6s", text)
        self.assertIn("Cases passed: 1/2", text)
        self.assertIn("Recorded build actions", text)
        self.assertIn("1m 43.7s", text)

    def test_subprocess_timing_includes_success_failure_and_safe_labels(self):
        with tempfile.TemporaryDirectory() as directory:
            with patch("buildctl.runner.ROOT", Path(directory)):
                build = Build({"toolchain": {}}, "fast", ["unit"])
                build._current_action = "unit"
                with patch.object(build, "_execute_command") as execute:
                    build._command("core-unit", "cargo", "test")
                    execute.side_effect = RuntimeError("fixture failure")
                    with self.assertRaises(RuntimeError):
                        build._command("failed-fixture", "private argument")
                commands = build.report["commands"]
                self.assertEqual(
                    [(c["action"], c["name"], c["result"]) for c in commands],
                    [
                        ("unit", "core-unit", "passed"),
                        ("unit", "failed-fixture", "failed"),
                    ],
                )
                self.assertTrue(all(c["seconds"] >= 0 for c in commands))
                text = render(build.report, {}, {}, "fast")
                self.assertIn("Subprocess timings", text)
                self.assertIn("unit / core-unit", text)
                self.assertIn("unit / failed-fixture", text)
                self.assertNotIn("private argument", text)
                self.assertNotIn("fixture failure", text)

    def test_partial_failed_evidence_and_untrusted_labels(self):
        text = render(
            {
                "profile": "<script>",
                "actions": [
                    {
                        "name": "raw|data",
                        "seconds": -1,
                        "result": "failed",
                        "error": "private source",
                    }
                ],
            },
            {},
            {},
            "fast",
        )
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
