"""Pure guard tests; no fabricated actual CAD qualification."""
import unittest
from buildctl.preview import verify_wasm
from buildctl.wasm_cad import EDITOR_CASES, WINDOWS_EDITOR_CASES, PUBLICATION_CASES


class WasmPreviewTests(unittest.TestCase):
    def test_exact_windows_evidence_required(self):
        identity = {"remote_commit": "a" * 40, "runtime": {"revision": "b" * 40},
                    "platform": "windows", "forge": {"revision": "c" * 40, "step": "step0085"}}
        guest = {"schema": 1, "forge_step": "step0085", "lock_sha256": "9" * 64,
                 "identity": {"runtime_revision": "b" * 40,
                 "forge_revision": "c" * 40, "sha256": "d" * 64, "abi": 1}}
        features = {"native_runtime": False, "incoming_mcp": False, "assistant_connect": False}
        proof = {"result": "passed", "scope": "actual Windows owner publication and local editor; no package",
                 "build_identity": identity, "editor_identity": guest, "editor_sha256": "e" * 64,
                 "editor_cases": EDITOR_CASES + WINDOWS_EDITOR_CASES, "publication_cases": PUBLICATION_CASES,
                 "cli_sha256": "f" * 64, "consumer_sha256": "1" * 64,
                 "experimental_lock_sha256": "2" * 64, "private_verification_sha256": "3" * 64,
                 "editor_report_sha256": "4" * 64, "publication_report_sha256": "5" * 64}
        private = {"result": "passed", "platform": "win32", "scope": "public Runtime private CAD; no publication",
                   "build_identity": identity, "identity": guest, "report_sha256": "6" * 64,
                   **{key: proof[key] for key in ("cli_sha256", "consumer_sha256", "experimental_lock_sha256")}}
        editor = {"result": "passed", "cases": proof["editor_cases"]}
        publication = {"result": "passed", "cases": [
            {"case": name, "published": published, "original_preserved": True}
            for name, published in zip(PUBLICATION_CASES,
                [False, False, False, False, False, True, True, False, False], strict=True)]}
        verify_wasm(proof, private, editor, publication, features, "e" * 64, identity, guest, "Windows")
        for changed in (dict(proof, result="failed"), dict(proof, editor_cases=EDITOR_CASES),
                        dict(proof, editor_sha256="wrong"), dict(proof, build_identity={}),
                        dict(proof, editor_identity={}), dict(proof, publication_cases=[])):
            with self.assertRaises(ValueError):
                verify_wasm(changed, private, editor, publication, features, "e" * 64, identity, guest, "Windows")
        for changed in (dict(private, platform="linux"), dict(private, cli_sha256="wrong"),
                        dict(private, experimental_lock_sha256="wrong")):
            with self.assertRaises(ValueError):
                verify_wasm(proof, changed, editor, publication, features, "e" * 64, identity, guest, "Windows")
        with self.assertRaises(ValueError):
            verify_wasm(proof, private, dict(editor, cases=[]), publication, features, "e" * 64, identity, guest, "Windows")
        with self.assertRaises(ValueError):
            verify_wasm(proof, private, editor, publication, dict(features, native_runtime=True),
                        "e" * 64, identity, guest, "Windows")
        with self.assertRaises(ValueError):
            verify_wasm(proof, private, editor, publication, features, "e" * 64, identity, guest, "Linux")

        # Equal-but-absent proof hashes, malformed hashes, or mismatched guest
        # provenance are not successful acceptance.
        for key in ("cli_sha256", "consumer_sha256", "experimental_lock_sha256"):
            missing_proof = {k: v for k, v in proof.items() if k != key}
            missing_private = {k: v for k, v in private.items() if k != key}
            with self.assertRaises(ValueError):
                verify_wasm(missing_proof, missing_private, editor, publication,
                            features, "e" * 64, identity, guest, "Windows")
        for key in ("private_verification_sha256", "editor_report_sha256", "publication_report_sha256"):
            for bad in (None, "x" * 64, "a" * 63):
                with self.assertRaises(ValueError):
                    verify_wasm(dict(proof, **{key: bad}), private, editor, publication,
                                features, "e" * 64, identity, guest, "Windows")
        for bad_guest in (dict(guest, forge_step="step0084"), dict(guest, lock_sha256="wrong"),
                          dict(guest, identity=dict(guest["identity"], abi=2))):
            with self.assertRaises(ValueError):
                verify_wasm(dict(proof, editor_identity=bad_guest), dict(private, identity=bad_guest),
                            editor, publication, features, "e" * 64, identity, bad_guest, "Windows")
        for bad_case in (dict(publication["cases"][0], published=True),
                         dict(publication["cases"][0], original_preserved=False)):
            with self.assertRaises(ValueError):
                verify_wasm(proof, private, editor,
                            dict(publication, cases=[bad_case] + publication["cases"][1:]),
                            features, "e" * 64, identity, guest, "Windows")
