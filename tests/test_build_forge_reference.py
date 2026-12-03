"""Verify exact generated contract bytes across Windows-style Git checkouts."""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

from buildctl.forge_reference import verify

ROOT = Path(__file__).resolve().parents[1]
REL = "src/forge_reference/modeling.json"


class ForgeReferenceTests(unittest.TestCase):
    def test_exact_checkout_and_tamper_denial(self):
        def git(root, *args):
            subprocess.run(["git", "-C", str(root), *args], check=True,
                           capture_output=True)

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            git(root, "init", "--quiet")
            git(root, "config", "core.autocrlf", "true")
            shutil.copyfile(ROOT / ".gitattributes", root / ".gitattributes")
            folder = root / "src/forge_reference"
            folder.mkdir(parents=True)
            for name in ("modeling.json", "provenance.json"):
                shutil.copyfile(ROOT / "src/forge_reference" / name, folder / name)
            raw = (folder / "modeling.json").read_bytes()
            git(root, "add", ".gitattributes", REL)
            (folder / "modeling.json").unlink()
            git(root, "checkout", "--", REL)
            self.assertEqual((folder / "modeling.json").read_bytes(), raw)

            identity = json.loads((folder / "provenance.json").read_text(
                encoding="utf-8"))["forge"]
            runtime = root / "runtime-checkout"
            (runtime / "runtime").mkdir(parents=True)
            manifest = {"forge": {"repo": identity["repository"],
                                  "commit": identity["revision"],
                                  "step": identity["step"],
                                  "package_version": identity["package_version"]}}
            (runtime / "runtime/sources.json").write_text(json.dumps(manifest), encoding="utf-8")
            self.assertEqual(verify(root, runtime, identity)["result"], "passed")
            (folder / "modeling.json").write_bytes(raw.replace(b"\n", b"\r\n"))
            with self.assertRaisesRegex(ValueError, "Git blob mismatch"):
                verify(root, runtime, identity)
            (folder / "modeling.json").write_bytes(raw)
            with self.assertRaisesRegex(ValueError, "pinned Forge identity"):
                verify(root, runtime, {**identity, "step": "step0000"})
