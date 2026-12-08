"""Identity/embedding tests without compiling a guest or starting CAD."""

import hashlib
import json
import tempfile
import unittest
from pathlib import Path

from buildctl.unified_guest import identity, verify_embedding


class UnifiedGuestTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.runtime = self.root / "runtime"
        (self.runtime / "build").mkdir(parents=True)
        self.guest = self.runtime / "build/forge_unified.wasm"
        self.guest.write_bytes(b"\0asm\1\0\0\0unified fixture")
        self.lock = self.runtime / "Cargo.lock"
        self.lock.write_bytes(b"fixture lock")
        self.build = {
            "runtime": {"revision": "a" * 40},
            "forge": {"revision": "b" * 40, "step": "step0117"},
        }
        self.manifest = {
            "schema": 1,
            "guest": self.guest.name,
            "identity": {
                "runtime_revision": "a" * 40,
                "forge_revision": "b" * 40,
                "sha256": hashlib.sha256(self.guest.read_bytes()).hexdigest(),
                "abi": 4,
            },
            "lock_sha256": hashlib.sha256(self.lock.read_bytes()).hexdigest(),
        }
        self.manifest_path = self.runtime / "build/unified-guest.json"
        self.manifest_path.write_text(json.dumps(self.manifest), encoding="utf-8")
        self.binary = self.root / "remote"
        self.legacy = b"\0asm\1\0\0\0\x01\x01\x00"

    def test_exact_identity_projects_both_modes_from_one_guest(self):
        guest, execution, validation = identity(self.runtime, self.build)
        self.assertEqual(guest, self.guest)
        self.assertEqual(execution, dict(self.manifest, forge_step="step0117"))
        self.assertEqual(
            validation,
            {
                "schema": 2,
                "guest": guest.name,
                "identity": {
                    "runtime_revision": "a" * 40,
                    "forge_revision": "b" * 40,
                    "forge_step": "step0117",
                    "guest_sha256": self.manifest["identity"]["sha256"],
                },
                "lock_sha256": [self.manifest["lock_sha256"]],
            },
        )

    def test_reject_stale_identity_wrong_abi_lock_and_guest(self):
        for bad in (
            dict(self.manifest, schema=2),
            dict(self.manifest, guest="../forge_unified.wasm"),
            dict(self.manifest, lock_sha256="0" * 64),
            dict(self.manifest, identity=dict(self.manifest["identity"], abi=3)),
            dict(self.manifest, identity=dict(self.manifest["identity"], abi=4.0)),
            dict(
                self.manifest,
                identity=dict(self.manifest["identity"], runtime_revision="0" * 40),
            ),
            dict(
                self.manifest,
                identity=dict(self.manifest["identity"], forge_revision="0" * 40),
            ),
        ):
            with self.subTest(manifest=bad):
                self.manifest_path.write_text(json.dumps(bad), encoding="utf-8")
                with self.assertRaises(ValueError):
                    identity(self.runtime, self.build)
        self.manifest_path.write_text(json.dumps(self.manifest), encoding="utf-8")
        self.guest.write_bytes(b"changed")
        with self.assertRaises(ValueError):
            identity(self.runtime, self.build)

    def test_exactly_one_product_module_and_no_additional_core_candidate(self):
        guest, execution, validation = identity(self.runtime, self.build)
        module = guest.read_bytes()
        # Incidental magic bytes were observed in both real product binaries.
        raw = b"prefix\0asm\1\0\0\0S" + module + b"suffix\0asm\1\0\0\0\x80"
        self.binary.write_bytes(raw)
        verify_embedding(self.binary, guest, execution, validation)
        for bad in (
            b"no module",
            raw + module,
            raw + self.legacy,
            raw + b"\0asm\1\0\0\0\x00\x01\x00",
        ):
            with self.subTest(binary=bad):
                self.binary.write_bytes(bad)
                with self.assertRaises(ValueError):
                    verify_embedding(self.binary, guest, execution, validation)

    def test_modes_must_reference_the_same_identity(self):
        guest, execution, validation = identity(self.runtime, self.build)
        self.binary.write_bytes(guest.read_bytes())
        for bad in (
            dict(validation, lock_sha256=["0" * 64]),
            dict(validation, guest="forge_execution.wasm"),
            dict(
                validation,
                identity=dict(validation["identity"], guest_sha256="0" * 64),
            ),
            dict(
                validation,
                identity=dict(validation["identity"], forge_step="step0000"),
            ),
        ):
            with self.subTest(validation=bad):
                with self.assertRaises(ValueError):
                    verify_embedding(self.binary, guest, execution, bad)


if __name__ == "__main__":
    unittest.main()
