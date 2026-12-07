"""Scheduler tests without a SolidCraft or Forge runtime."""

import tempfile
import threading
import unittest
from pathlib import Path

from remote_qualification.native_schedule import run_cases


class NativeScheduleTests(unittest.TestCase):
    def test_independent_workspaces_overlap_and_every_result_is_retained(self):
        barrier = threading.Barrier(2)

        def case(value):
            def run(root):
                (root / "model.sc").write_text(value, encoding="utf-8")
                barrier.wait(timeout=5)
                self.assertEqual((root / "model.sc").read_text(encoding="utf-8"), value)
                return {"result": "passed", "value": value}

            return run

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            rows = dict(
                run_cases(root, [("one", case("one")), ("two", case("two"))], 2)
            )
            self.assertEqual(set(rows), {"one", "two"})
            for name, result in rows.items():
                self.assertEqual(result["result"], "passed", result)
                self.assertEqual(result["value"], name)
                self.assertGreaterEqual(result["seconds"], 0)

    def test_error_retained_without_skipping_other_cases(self):
        def fail(_):
            raise RuntimeError("deliberate failure")

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            rows = dict(
                run_cases(
                    root,
                    [("failed", fail), ("good", lambda _: {"result": "passed"})],
                    1,
                )
            )
            self.assertEqual(rows["failed"]["result"], "failed")
            self.assertEqual(rows["failed"]["error"], "deliberate failure")
            self.assertEqual(rows["good"]["result"], "passed")
            with self.assertRaises(ValueError):
                list(run_cases(root, [("same", fail), ("same", fail)], 2))
            with self.assertRaises(ValueError):
                list(run_cases(root, [], 5))
