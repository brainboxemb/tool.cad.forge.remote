"""Verify the exact reviewed named fixture before running expensive CAD qualification."""

import json
import shutil
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from buildctl import wasm_cad


class NamedReferenceTests(unittest.TestCase):
    def test_exact_schema_blobs_and_manifest_fail_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            folder = root / "contract"
            shutil.copytree(Path("src/wasm_contract"), folder)
            with patch.object(wasm_cad, "CONTRACTS", folder):
                proof = wasm_cad.verify_named_reference()
                self.assertEqual(
                    set(proof["records"]),
                    {"solid.box", "solid.sphere", "inspect.measure"},
                )
                path = folder / "solid.box.json"
                exact = path.read_bytes()
                path.write_bytes(exact + b" ")
                with self.assertRaisesRegex(ValueError, "reviewed blob"):
                    wasm_cad.verify_named_reference()
                path.write_bytes(exact)
                source = folder / "describe-source.json"
                exact_source = source.read_bytes()
                data = json.loads(exact_source)
                data["registry_sha256"] = "0" * 64
                source.write_text(json.dumps(data), encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "capture provenance"):
                    wasm_cad.verify_named_reference()
                source.write_bytes(exact_source)
                self.assertEqual(wasm_cad.verify_named_reference(), proof)
                manifest = folder / "manifest.json"
                manifest.write_bytes(manifest.read_bytes() + b" ")
                with self.assertRaisesRegex(ValueError, "reviewed policy"):
                    wasm_cad.verify_named_reference()
