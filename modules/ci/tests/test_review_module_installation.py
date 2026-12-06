"""Temporary review-only independent package installation and style evidence."""

import difflib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
import venv


ROOT = Path(__file__).resolve().parents[3]
CLOSURES = {
    "build": ("build",),
    "verification": ("build", "verification"),
    "release": ("build", "verification", "release"),
    "ci": ("build", "verification", "release", "ci"),
}


class ReviewModuleInstallation(unittest.TestCase):
    def test_independent_editable_installations(self):
        env = dict(os.environ)
        env.pop("PYTHONPATH", None)
        env["PYTHONNOUSERSITE"] = "1"
        for owner, closure in CLOSURES.items():
            with self.subTest(owner=owner), tempfile.TemporaryDirectory(prefix="remote-module-") as directory:
                venv.EnvBuilder(with_pip=True).create(directory)
                python = Path(directory) / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
                command = [str(python), "-m", "pip", "--disable-pip-version-check", "install"]
                for dependency in closure:
                    command += ["-e", str(ROOT / "modules" / dependency)]
                subprocess.run(command, cwd=ROOT, env=env, check=True, timeout=240)
                subprocess.run([python, "-m", "pip", "check"], cwd=ROOT, env=env, check=True, timeout=30)
                for pattern in (["test_build_*.py", "test_module_ownership.py"] if owner == "ci" else ["test_build_*.py"]):
                    subprocess.run([python, "-m", "unittest", "discover", "-s", str(ROOT / "modules" / owner / "tests"), "-p", pattern],
                                   cwd=ROOT, env=env, check=True, timeout=120)
                print(f"INDEPENDENT_INSTALL_PASSED {owner}", flush=True)

    @unittest.skipIf(os.name == "nt", "Formatting review is platform-independent")
    def test_read_only_formatting_review(self):
        with tempfile.TemporaryDirectory(prefix="remote-style-") as directory:
            root = Path(directory)
            shutil.copyfile(ROOT / "ruff.toml", root / "ruff.toml")
            shutil.copytree(ROOT / "modules", root / "modules",
                            ignore=shutil.ignore_patterns("__pycache__", "*.egg-info", ".ruff_cache"))
            # Never modify the CI checkout; review formatting and import order only.
            shutil.rmtree(root / "modules" / "ci" / "tests" / "__pycache__", ignore_errors=True)
            (root / "modules/ci/tests/test_review_module_installation.py").unlink()
            subprocess.run([sys.executable, "-m", "ruff", "check", "--select", "I", "--fix", "modules"],
                           cwd=root, check=True, timeout=60)
            subprocess.run([sys.executable, "-m", "ruff", "format", "modules"], cwd=root, check=True, timeout=60)
            for path in sorted((root / "modules").rglob("*.py")):
                rel = path.relative_to(root).as_posix()
                before = (ROOT / rel).read_text(encoding="utf-8").splitlines()
                after = path.read_text(encoding="utf-8").splitlines()
                if before == after:
                    continue
                print(f"STYLE_FILE_BEGIN {rel}", flush=True)
                for line in difflib.unified_diff(before, after, lineterm=""):
                    print("STYLE_DIFF " + line, flush=True)
                print("STYLE_FILE_END", flush=True)
            result = subprocess.run([sys.executable, "-m", "ruff", "check", "--output-format", "concise", "modules"],
                                    cwd=root, text=True, capture_output=True, timeout=60)
            for line in result.stdout.splitlines():
                print("STYLE_LINT " + line, flush=True)
            self.assertIn(result.returncode, (0, 1))
