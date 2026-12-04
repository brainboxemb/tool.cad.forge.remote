"""Pure guard tests; no fabricated actual CAD qualification."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from buildctl import package_checksums
from buildctl.preview import package_wasm, verify_wasm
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

    def test_portable_directory_binds_exact_reports_and_refuses_tampering(self):
        # Synthetic packaging inputs, not evidence that any CAD operation ran.
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binary = root / "forge-cad-remote.exe"
            binary.write_bytes(b"synthetic executable")
            build = root / "build"
            build.mkdir()
            (root / "docs/preview").mkdir(parents=True)
            (root / "docs/preview/wasm.md").write_text("Preview instructions", encoding="utf-8")
            (root / "Cargo.toml").write_text('[package]\nversion = "0.1.0"\n', encoding="utf-8")
            for name in ("CHANGELOG.md", "LICENSE", "NOTICE.md",
                         "docs/user_manual.md", "docs/developer_manual.md"):
                (root / name).write_text(name, encoding="utf-8")
            (root / "LICENSES").mkdir()
            (root / "LICENSES/example.txt").write_text("Notice", encoding="utf-8")
            for model in ("simple-box", "csg-cube"):
                folder = root / "tests/fixtures/catalog" / model
                folder.mkdir(parents=True)
                (folder / "model.py").write_text("# synthetic " + model, encoding="utf-8")
            lock = root / "tests/wasm-cad/Cargo.lock"
            lock.parent.mkdir()
            lock.write_bytes(b"synthetic lock")
            identity = {"remote_commit": "a" * 40, "runtime": {"revision": "b" * 40},
                        "platform": "windows", "archive_id": "fixture",
                        "forge": {"revision": "c" * 40, "step": "step0085"}}
            guest = {"schema": 1, "forge_step": "step0085", "lock_sha256": "9" * 64,
                     "identity": {"runtime_revision": "b" * 40, "forge_revision": "c" * 40,
                                  "sha256": "d" * 64, "abi": 1}}
            features = {"native_runtime": False, "incoming_mcp": False, "assistant_connect": False}
            scope = "public Runtime private CAD; no publication"
            cases = (["generic-fixture"], ["catalog-fixture"], ["csg-fixture"])

            def write(name, value):
                path = build / name
                path.write_text(json.dumps(value), encoding="utf-8")
                return package_checksums.digest(path)

            write("build-identity.json", identity)
            actual_hash = write("wasm-generic-private-results.json",
                                {"result": "passed", "scope": scope})
            lock_hash = package_checksums.digest(lock)
            private = {"result": "passed", "platform": "win32", "scope": scope,
                       "build_identity": identity, "identity": guest, "report_sha256": actual_hash,
                       "cli_sha256": "f" * 64, "consumer_sha256": "1" * 64,
                       "experimental_lock_sha256": lock_hash,
                       **dict(zip(("generic_cases", "catalog_cases", "csg_catalog_cases"), cases))}
            private_hash = write("wasm-generic-private-verification.json", private)
            editor = {"result": "passed", "cases": EDITOR_CASES + WINDOWS_EDITOR_CASES}
            editor_hash = write("wasm-editor-results.json", editor)
            publication = {"result": "passed", "cases": [
                {"case": name, "published": published, "original_preserved": True}
                for name, published in zip(PUBLICATION_CASES,
                    [False, False, False, False, False, True, True, False, False], strict=True)]}
            publication_hash = write("wasm-publication-results.json", publication)
            proof = {"result": "passed", "scope": "actual Windows owner publication and local editor; no package",
                     "editor_sha256": package_checksums.digest(binary), "build_identity": identity,
                     "editor_identity": guest, "editor_cases": editor["cases"], "publication_cases": PUBLICATION_CASES,
                     "private_verification_sha256": private_hash, "editor_report_sha256": editor_hash,
                     "publication_report_sha256": publication_hash,
                     **{key: private[key] for key in ("cli_sha256", "consumer_sha256", "experimental_lock_sha256")}}
            write("wasm-windows-editor-verification.json", proof)
            config = {"shared_runtime": {"revision": "b" * 40}, "toolchain": {"solidcraft": "0.54.1"}}

            def package():
                with (patch("buildctl.preview.platform.system", return_value="Windows"),
                      patch("buildctl.preview.subprocess.check_output", side_effect=[
                          "a" * 40, json.dumps(identity), json.dumps(guest), json.dumps(features)]),
                      patch("buildctl.wasm_cad.verify_generic_results", return_value=cases)):
                    return package_wasm(root, binary, config)

            # A changed acceptance report cannot create a preview.
            report = build / "wasm-editor-results.json"
            original = report.read_bytes()
            report.write_bytes(original + b" ")
            with self.assertRaisesRegex(ValueError, "qualification input changed"):
                package()
            output = build / "preview"
            self.assertFalse(output.exists())
            report.write_bytes(original)
            manifest = package()
            package_checksums.verify(output)
            self.assertEqual(manifest["status"], "experimental-wasm-preview")
            self.assertEqual(manifest["manual_acceptance"], "not-run")
            self.assertEqual(manifest["features"], features)
            self.assertEqual(manifest["runtime_guest"], guest)
            self.assertEqual(len(manifest["qualification_sha256"]), 5)
            for name, expected in manifest["qualification_sha256"].items():
                self.assertEqual(package_checksums.digest(output / name), expected)
            for model in ("simple-box", "csg-cube"):
                self.assertEqual((output / "examples" / (model + ".py")).read_bytes(),
                                 (root / "tests/fixtures/catalog" / model / "model.py").read_bytes())
            self.assertFalse((output / "validation-worker.exe").exists())
            original_checksums = (output / "SHA256SUMS").read_bytes()
            binary.write_bytes(b"changed executable")
            with self.assertRaisesRegex(ValueError, "qualification"):
                package()
            self.assertEqual((output / "SHA256SUMS").read_bytes(), original_checksums)
            package_checksums.verify(output)
