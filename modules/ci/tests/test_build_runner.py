"""Verify the bounded combined Runtime guest invocation and its evidence."""

import json
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace

from buildctl.runner import Build


class GuestPreparationTests(unittest.TestCase):
    def test_combined_guest_preparation_retains_both_gate_timings(self):
        for fault in (None, "missing", "partial", "red", "process"):
            with self.subTest(fault=fault), tempfile.TemporaryDirectory() as directory:
                self._check_guest_preparation(Path(directory), fault)

    def _check_guest_preparation(self, root, fault):
        runtime = root / "runtime"
        output = root / "output"
        report = runtime / "build/report.json"
        report.parent.mkdir(parents=True)
        output.mkdir()
        retained = output / "shared-runtime-wasm-guests.json"
        report.write_text("stale", encoding="utf-8")
        retained.write_text("stale", encoding="utf-8")
        calls = []
        proof = {
            "profile": "wasmtime-staged-combined",
            "result": "passed",
            "actions": [
                {"name": name, "result": "passed", "seconds": seconds}
                for name, seconds in (
                    ("validate", 1.0),
                    ("prepare-forge", 2.0),
                    ("wasmtime-staged-python-build", 30.0),
                    ("wasmtime-staged-source-build", 20.0),
                )
            ],
        }

        def command(label, *args, env):
            calls.append((label, args))
            self.assertFalse(report.exists())
            self.assertFalse(retained.exists())
            self.assertEqual(
                [env[key] for key in ("BUILD_EXTENDED", "BUILD_TARGET", "BUILD_PROFILE")],
                ["0", "", ""],
            )
            if fault == "missing":
                return
            if fault == "partial":
                proof["actions"].pop()
            if fault in ("red", "process"):
                proof["actions"][-1]["result"] = "failed"
                proof["result"] = "failed"
            report.write_text(json.dumps(proof), encoding="utf-8")
            if fault == "process":
                raise RuntimeError("guest build failed")

        build = SimpleNamespace(
            runtime_path=runtime, output=output, _command=command
        )
        if fault is None:
            Build._prepare_wasm_guests(build)
        elif fault == "missing":
            with self.assertRaises(FileNotFoundError):
                Build._prepare_wasm_guests(build)
        elif fault == "process":
            with self.assertRaisesRegex(RuntimeError, "guest build failed"):
                Build._prepare_wasm_guests(build)
        else:
            with self.assertRaisesRegex(ValueError, "Incomplete combined"):
                Build._prepare_wasm_guests(build)
        self.assertEqual(
            calls,
            [
                (
                    "wasm-cad-shared-guests",
                    (
                        sys.executable,
                        runtime / "modules/ci/run.py",
                        "--profile",
                        "wasmtime-staged-combined",
                    ),
                )
            ],
        )
        if fault == "missing":
            self.assertFalse(retained.exists())
        else:
            self.assertEqual(json.loads(retained.read_text(encoding="utf-8")), proof)
