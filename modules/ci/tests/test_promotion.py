"""Exact promotion evidence must never substitute an unrelated CI result."""

import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from buildctl.ci_support import promotion_run


class PromotionTests(unittest.TestCase):
    repo = "owner/repo"
    head = "a" * 40
    base = "b" * 40
    plan = {
        "profile": "extended",
        "secondary_profile": "platform",
        "matrix": ["windows-latest"],
    }

    def check(
        self,
        *,
        change=None,
        job_change=None,
        artifact_change=None,
        fork=False,
        parents=None,
        tree="tree",
        missing=False,
    ):
        event = {
            "pull_request": {
                "head": {
                    "ref": "dev",
                    "sha": self.head,
                    "repo": {"full_name": "fork/repo" if fork else self.repo},
                },
                "base": {
                    "ref": "main",
                    "sha": self.base,
                    "repo": {"full_name": self.repo},
                },
            }
        }
        run = {
            "id": 123,
            "run_number": 10,
            "path": ".github/workflows/ci.yml",
            "event": "push",
            "head_branch": "dev",
            "head_sha": self.head,
            "repository": {"full_name": self.repo},
            "head_repository": {"full_name": self.repo},
            "status": "completed",
            "conclusion": "success",
            "run_attempt": 1,
        }
        run.update(change or {})
        jobs = [
            {"name": name, "conclusion": "success", "steps": []}
            for name in (
                "plan",
                "verify (ubuntu-latest)",
                "qualify (windows-latest)",
                "ci",
            )
        ]
        jobs[-1]["steps"] = [
            {"name": "Qualified extended / platform", "conclusion": "success"}
        ]
        if job_change:
            job_change(jobs)
        artifacts = [
            {
                "name": name,
                "expired": False,
                "size_in_bytes": 100,
                "digest": "sha256:" + "a" * 64,
                "workflow_run": {"id": 123, "head_sha": self.head},
            }
            for name in ("evidence-Linux-X64", "evidence-Windows-X64")
        ]
        if artifact_change:
            artifacts[-1].update(artifact_change)
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "event.json"
            path.write_text(json.dumps(event), encoding="utf-8")
            env = {
                "GITHUB_EVENT_NAME": "pull_request",
                "GH_TOKEN": "fixture",
                "GITHUB_REPOSITORY": self.repo,
                "GITHUB_EVENT_PATH": str(path),
            }
            responses = [
                {"workflow_runs": [] if missing else [run]},
                {"jobs": jobs},
                {"artifacts": artifacts},
            ]
            with (
                patch.dict(os.environ, env, clear=True),
                patch(
                    "buildctl.ci_support._git",
                    side_effect=[
                        parents or f"{self.base} {self.head}",
                        "tree",
                        tree,
                    ],
                ),
                patch("buildctl.ci_support._actions_api", side_effect=responses),
            ):
                return promotion_run(Path(directory), self.plan)

    def test_exact_completed_dev(self):
        self.assertEqual(self.check(), 123)

    def test_wrong_tree_parent_or_fork(self):
        self.assertIsNone(self.check(tree="different"))
        self.assertIsNone(self.check(parents=self.head))
        self.assertIsNone(self.check(fork=True))

    def test_missing_failed_or_wrong_run(self):
        self.assertIsNone(self.check(missing=True))
        for change in (
            {"conclusion": "failure"},
            {"status": "in_progress"},
            {"event": "pull_request"},
            {"head_sha": self.base},
            {"head_branch": "other"},
            {"run_attempt": 2},
            {"path": ".github/workflows/build.yml"},
        ):
            with self.subTest(change=change):
                self.assertIsNone(self.check(change=change))

    def test_all_platforms_and_exact_profile_required(self):
        self.assertIsNone(self.check(job_change=lambda jobs: jobs.pop(2)))
        self.assertIsNone(
            self.check(job_change=lambda jobs: jobs[2].update(conclusion="failure"))
        )
        self.assertIsNone(self.check(job_change=lambda jobs: jobs[-1].update(steps=[])))

    def test_retained_evidence_required(self):
        for change in ({"expired": True}, {"digest": None}, {"size_in_bytes": 0}):
            with self.subTest(change=change):
                self.assertIsNone(self.check(artifact_change=change))
