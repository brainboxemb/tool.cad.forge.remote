"""Verify the exact reviewed named fixture before running expensive CAD qualification."""
import shutil
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from buildctl import wasm_cad


class NamedReferenceTests(unittest.TestCase):
    def test_exact_schema_blobs_and_manifest_fail_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            qualification = root / "qualification"
            host = root / "host"
            folder = qualification / "fixtures/named"
            shutil.copytree(Path("tests/wasm-cad/fixtures/named"), folder)
            upstream = host / "contracts/solidcraft-0.54.1.json"
            upstream.parent.mkdir(parents=True)
            shutil.copyfile(folder / "manifest.json", upstream)
            with patch.multiple(wasm_cad, QUALIFICATION=qualification, HOST=host):
                proof = wasm_cad.verify_named_reference()
                self.assertEqual(set(proof["records"]), {"solid.box", "solid.sphere", "inspect.measure"})
                path = folder / "solid.box.json"
                exact = path.read_bytes()
                path.write_bytes(exact + b" ")
                with self.assertRaisesRegex(ValueError, "reviewed blob"):
                    wasm_cad.verify_named_reference()
                path.write_bytes(exact)
                upstream.write_bytes(upstream.read_bytes() + b" ")
                with self.assertRaisesRegex(ValueError, "pinned Runtime"):
                    wasm_cad.verify_named_reference()
