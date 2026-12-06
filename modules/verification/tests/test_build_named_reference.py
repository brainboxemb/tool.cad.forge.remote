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
            host = root / "host"
            folder = root / "contract"
            shutil.copytree(Path("src/wasm_contract"), folder)
            upstream = host / "contracts/solidcraft-0.54.1.json"
            upstream.parent.mkdir(parents=True)
            shutil.copyfile(folder / "manifest.json", upstream)
            with patch.multiple(wasm_cad, CONTRACTS=folder, HOST=host):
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
                # The compatibility host may have extra authority, which never expands ours.
                data = json.loads(upstream.read_text(encoding="utf-8"))
                data["commands"]["solid.sphere"]["variants"][0]["radius"] = "length_ref"
                upstream.write_text(json.dumps(data), encoding="utf-8")
                self.assertEqual(wasm_cad.verify_named_reference(), proof)
                data["commands"]["solid.sphere"]["blob"] = "0" * 40
                upstream.write_text(json.dumps(data), encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "pinned Runtime"):
                    wasm_cad.verify_named_reference()
                manifest = folder / "manifest.json"
                manifest.write_bytes(manifest.read_bytes() + b" ")
                with self.assertRaisesRegex(ValueError, "reviewed policy"):
                    wasm_cad.verify_named_reference()
