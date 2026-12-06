"""Temporary read-only review of the maintained Python style candidate."""

import ast
import difflib
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[3]


class StyleReview(unittest.TestCase):
    def test_candidate(self):
        with tempfile.TemporaryDirectory(prefix="remote-style-") as directory:
            root = Path(directory)
            shutil.copyfile(ROOT / "ruff.toml", root / "ruff.toml")
            shutil.copytree(ROOT / "modules", root / "modules",
                            ignore=shutil.ignore_patterns("__pycache__", "*.egg-info", ".ruff_cache"))
            (root / "modules/ci/tests/test_review_module_installation.py").unlink()
            subprocess.run([sys.executable, "-m", "ruff", "check", "--select", "I", "--fix", "modules"],
                           cwd=root, check=True, timeout=60)
            subprocess.run([sys.executable, "-m", "ruff", "format", "modules"], cwd=root, check=True, timeout=60)
            for path in sorted((root / "modules").rglob("*.py")):
                rel = path.relative_to(root).as_posix()
                before = (ROOT / rel).read_text(encoding="utf-8").splitlines()
                after = path.read_text(encoding="utf-8").splitlines()
                if before != after:
                    print(f"STYLE_FILE_BEGIN {rel}", flush=True)
                    for line in difflib.unified_diff(before, after, lineterm=""):
                        print("STYLE_DIFF " + line, flush=True)
                    print("STYLE_FILE_END", flush=True)
                if "/src/" not in rel:
                    continue
                tree = ast.parse(path.read_text(encoding="utf-8"))
                for scope in [tree, *(n for n in tree.body if isinstance(n, ast.ClassDef))]:
                    private = False
                    for node in scope.body:
                        if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
                            continue
                        if node.name.startswith("_") and node.name != "__init__":
                            private = True
                            continue
                        if private:
                            print(f"STEPDOWN {rel} {node.name}", flush=True)
                        args = [*node.args.posonlyargs, *node.args.args, *node.args.kwonlyargs]
                        missing = [a.arg for a in args if a.arg not in {"self", "cls"} and a.annotation is None]
                        if node.args.vararg and node.args.vararg.annotation is None:
                            missing.append("*" + node.args.vararg.arg)
                        if node.args.kwarg and node.args.kwarg.annotation is None:
                            missing.append("**" + node.args.kwarg.arg)
                        if node.returns is None or missing:
                            print(f"TYPES {rel} {node.name} {','.join(missing)} return={node.returns is None}", flush=True)
            result = subprocess.run([sys.executable, "-m", "ruff", "check", "--output-format", "concise", "modules"],
                                    cwd=root, text=True, capture_output=True, timeout=60)
            for line in result.stdout.splitlines():
                print("STYLE_LINT " + line, flush=True)
            self.assertIn(result.returncode, (0, 1))
