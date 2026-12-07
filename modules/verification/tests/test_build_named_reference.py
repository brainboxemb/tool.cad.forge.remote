"""Verify the exact reviewed named fixture before running expensive CAD qualification."""

import hashlib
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

    def test_all_reviewed_manifest_and_schema_bytes(self):
        literal = Path("src/wasm_contract")
        editor = Path("src/wasm_editor_contract")
        simple = Path("tests/fixtures/catalog/simple-box")
        csg = Path("tests/fixtures/catalog/csg-cube")
        manifests = (
            (literal, "9078a9e48217956fcf9217fdfb53348c1353c826"),
            (editor, "60b096076a188d32ec81261cacf40929fa3ef21b"),
            (simple, "60b096076a188d32ec81261cacf40929fa3ef21b"),
            (csg, "529b29c6135297e7f502146f0c64be2cae317765"),
        )

        def blob(raw):
            return hashlib.sha1(
                f"blob {len(raw)}".encode("ascii") + bytes(1) + raw
            ).hexdigest()

        capture = json.loads((literal / "describe-source.json").read_bytes())
        for folder, expected in manifests:
            with self.subTest(folder=folder):
                raw = (folder / "manifest.json").read_bytes()
                self.assertEqual(blob(raw), expected)
                manifest = json.loads(raw)
                self.assertEqual(manifest["backend_version"], capture["version"])
                self.assertEqual(
                    manifest["registry_sha256"], capture["registry_sha256"]
                )
                for name, row in manifest["commands"].items():
                    filename = name + ".json"
                    source = next(
                        p / filename
                        for p in (folder, literal, simple)
                        if (p / filename).is_file()
                    )
                    data = source.read_bytes()
                    self.assertEqual(len(data), row["bytes"])
                    self.assertEqual(blob(data), row["blob"])
                    self.assertEqual(json.loads(data)[0]["id"], name)
