"""Private technical evidence is never a desktop acceptance substitute."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from buildctl import wasm_cad


class PrivateCadProofTests(unittest.TestCase):
    def test_private_proof_never_claims_editor_or_publication(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "proof.json"
            wasm_cad.write_private_proof(
                path,
                {"cases": ["actual-box"], "consumer_sha256": "fixture"},
            )
            proof = json.loads(path.read_text())
            self.assertEqual(proof["result"], "passed")
            self.assertFalse(proof["integrated"])
            self.assertEqual(proof["desktop_publication"], "not tested")
            self.assertNotIn("editor_sha256", proof)
            for key in ("editor_sha256", "editor_identity", "publication_cases"):
                with self.assertRaises(ValueError):
                    wasm_cad.write_private_proof(path, {key: "invalid"})

    def test_private_mode_refuses_desktop_before_any_actual_work(self):
        with patch.object(wasm_cad, "verify_lock") as verify:
            with self.assertRaisesRegex(ValueError, "cannot accept a desktop"):
                wasm_cad.test(
                    Path("unused"), Path("unused-editor"), private_only=True
                )
            verify.assert_not_called()
