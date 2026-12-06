"""Unit tests for procfs sampling; real memory evidence comes from acceptance."""

import tempfile
import unittest
from pathlib import Path

from buildctl.validation_resources import sample_tree, summarize


class ResourceTests(unittest.TestCase):
    def write_process(self, root, pid, rss, children=(), tid=None):
        directory = root / str(pid)
        task = directory / "task" / str(tid or pid)
        task.mkdir(parents=True, exist_ok=True)
        (directory / "status").write_text(f"VmRSS: {rss} kB\n")
        (task / "children").write_text(" ".join(map(str, children)))

    def test_tree_deduplicates_and_follows_nonleader_threads(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.write_process(root, 10, 10, [11])
            self.write_process(root, 10, 10, [11, 12], tid=13)
            self.write_process(root, 11, 20, [14])
            self.write_process(root, 12, 30)
            self.write_process(root, 14, 40)
            sample = sample_tree(10, root)
            self.assertEqual(
                sample,
                {
                    "root_rss_bytes": 10240,
                    "descendant_rss_bytes": 92160,
                    "descendants_observed": 3,
                    "complete": True,
                },
            )

    def test_disappearing_process_is_not_a_complete_zero(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.write_process(root, 10, 10, [11])
            sample = sample_tree(10, root)
            self.assertFalse(sample["complete"])
            report = summarize([sample])
            self.assertEqual(report["status"], "unavailable")
            self.assertIsNone(report["aggregate_peak_rss_bytes"])

    def test_aggregate_is_concurrent_not_sum_of_separate_peaks(self):
        report = summarize(
            [
                {
                    "root_rss_bytes": 80,
                    "descendant_rss_bytes": 10,
                    "descendants_observed": 1,
                    "complete": True,
                },
                {
                    "root_rss_bytes": 40,
                    "descendant_rss_bytes": 60,
                    "descendants_observed": 1,
                    "complete": True,
                },
                {
                    "root_rss_bytes": 1000,
                    "descendant_rss_bytes": 0,
                    "descendants_observed": 0,
                    "complete": False,
                },
            ]
        )
        self.assertEqual(report["aggregate_peak_rss_bytes"], 100)
        self.assertEqual(report["root_peak_rss_bytes"], 80)
        self.assertEqual(report["descendant_peak_rss_bytes"], 60)
        self.assertEqual(report["status"], "partial")
        self.assertEqual(report["partial_samples"], 1)

    def test_no_samples_is_unavailable(self):
        self.assertEqual(summarize([])["status"], "unavailable")

    def test_process_limit_marks_sample_partial(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.write_process(root, 10, 10, list(range(11, 90)))
            for pid in range(11, 90):
                self.write_process(root, pid, 1)
            self.assertFalse(sample_tree(10, root)["complete"])
