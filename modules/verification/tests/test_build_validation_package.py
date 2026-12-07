"""Identity, binary hash, and paired qualification guards without compiling Wasmtime."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from buildctl.validation_package import (
    CASES,
    LOCKS,
    NAME,
    build,
    digest,
    verify_guest,
    verify_linked,
    verify_pair,
    verify_worker,
)


class WorkerPackageTests(unittest.TestCase):
    def test_exact_identity_hash_and_pair(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "build").mkdir()
            binary = root / "remote"
            binary.write_bytes(b"remote")
            worker = root / NAME
            worker.write_bytes(b"worker")
            identity = {
                "runtime": {"revision": "a" * 40},
                "forge": {"revision": "b" * 40, "step": "step0077"},
            }
            expected = {
                "runtime_revision": "a" * 40,
                "forge_revision": "b" * 40,
                "forge_step": "step0077",
                "guest_sha256": "c" * 64,
            }
            manifest = {
                "schema": 2,
                "result": "passed",
                "executable": NAME,
                "executable_sha256": digest(worker),
                "identity": expected,
                "lock_sha256": ["d" * 64],
            }
            self.assertEqual(
                verify_worker(root, manifest, identity, ["d" * 64]), expected
            )
            for bad in (
                dict(manifest, result="failed"),
                dict(manifest, executable="../worker"),
                dict(manifest, identity=dict(expected, forge_step="step0000")),
                dict(manifest, lock_sha256=[]),
                dict(manifest, schema=1),
                dict(manifest, lock_sha256=["d" * 64] * 3),
            ):
                with self.assertRaises(ValueError):
                    verify_worker(root, bad, identity, ["d" * 64])
            proof = {
                "result": "passed",
                "identity": expected,
                "build_identity": identity,
                "binary_sha256": digest(binary),
                "worker_sha256": digest(worker),
                "cases": sorted(CASES),
            }
            (root / "build/validation-worker.json").write_text(
                json.dumps(manifest), encoding="utf-8"
            )
            evidence = root / "build/validation-acceptance.json"
            evidence.write_text(json.dumps(proof), encoding="utf-8")
            with patch(
                "buildctl.validation_package.embedded_identity", return_value=expected
            ):
                self.assertEqual(verify_pair(root, binary, identity), (manifest, proof))
                for bad in (
                    dict(proof, cases=[]),
                    dict(proof, binary_sha256="wrong"),
                    dict(proof, worker_sha256="wrong"),
                ):
                    evidence.write_text(json.dumps(bad), encoding="utf-8")
                    with self.assertRaises(ValueError):
                        verify_pair(root, binary, identity)
                evidence.write_text(json.dumps(proof), encoding="utf-8")
                worker.write_bytes(b"changed")
                with self.assertRaises(ValueError):
                    verify_pair(root, binary, identity)

    def test_linked_packaging_requires_exact_no_sibling_proof(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            runtime = root / ".deps/forge-runtime"
            (runtime / "build").mkdir(parents=True)
            output = root / "build"
            output.mkdir()
            binary = root / "remote"
            binary.write_bytes(b"remote")
            guest = runtime / "build/forge_project_input.wasm"
            guest.write_bytes(b"guest")
            lock = runtime / "Cargo.lock"
            lock.write_bytes(b"lock")
            identity = {
                "runtime": {"revision": "a" * 40},
                "forge": {"revision": "b" * 40, "step": "step0117"},
            }
            expected = {
                "runtime_revision": "a" * 40,
                "forge_revision": "b" * 40,
                "forge_step": "step0117",
                "guest_sha256": digest(guest),
            }
            manifest = {
                "schema": 2,
                "guest": guest.name,
                "identity": expected,
                "lock_sha256": [digest(lock)],
            }
            proof = {
                "result": "passed",
                "identity": expected,
                "build_identity": identity,
                "binary_sha256": digest(binary),
                "binary_bytes": binary.stat().st_size,
                "no_sibling": True,
                "cases": sorted(CASES),
            }
            (output / "validation-guest.json").write_text(json.dumps(manifest))
            evidence = output / "linked-validation-acceptance.json"
            evidence.write_text(json.dumps(proof))
            with patch(
                "buildctl.validation_package.embedded_identity", return_value=expected
            ) as embedded:
                self.assertEqual(
                    verify_linked(root, binary, identity), (manifest, proof)
                )
                for bad in (
                    dict(proof, result="failed"),
                    dict(proof, no_sibling=False),
                    dict(proof, cases=[]),
                    dict(proof, cases=sorted(CASES) + [next(iter(CASES))]),
                    dict(proof, worker_sha256="unexpected"),
                    dict(proof, binary_sha256="wrong"),
                    dict(proof, binary_bytes=0),
                    dict(proof, build_identity={}),
                ):
                    evidence.write_text(json.dumps(bad))
                    with self.assertRaises(ValueError):
                        verify_linked(root, binary, identity)
                evidence.write_text(json.dumps(proof))
                embedded.return_value = {}
                with self.assertRaises(ValueError):
                    verify_linked(root, binary, identity)
                embedded.return_value = expected
                guest.write_bytes(b"changed")
                with self.assertRaises(ValueError):
                    verify_linked(root, binary, identity)

    def test_guest_schema_lock_and_bytes_are_exact(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            guest = root / "forge_project_input.wasm"
            guest.write_bytes(b"fixture")
            identity = {
                "runtime": {"revision": "a" * 40},
                "forge": {"revision": "b" * 40, "step": "step0077"},
            }
            expected = {
                "runtime_revision": "a" * 40,
                "forge_revision": "b" * 40,
                "forge_step": "step0077",
                "guest_sha256": digest(guest),
            }
            manifest = {
                "schema": 2,
                "guest": guest.name,
                "identity": expected,
                "lock_sha256": ["d" * 64],
            }
            self.assertEqual(
                verify_guest(root, manifest, identity, ["d" * 64]), (guest, expected)
            )
            for bad in (
                dict(manifest, schema=1),
                dict(manifest, guest="../fixture.wasm"),
                dict(manifest, guest="forge_source_input.wasm"),
                dict(manifest, lock_sha256=["e" * 64]),
                dict(manifest, identity=dict(expected, runtime_revision="0" * 40)),
            ):
                with self.assertRaises(ValueError):
                    verify_guest(root, bad, identity, ["d" * 64])
            guest.write_bytes(b"changed")
            with self.assertRaises(ValueError):
                verify_guest(root, manifest, identity, ["d" * 64])

    def test_worker_cache_restores_sources_but_requires_fresh_package(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "build").mkdir()
            runtime = root / "runtime"
            runtime.mkdir()
            identity = {
                "runtime": {"revision": "a" * 40},
                "forge": {"revision": "b" * 40, "step": "step0077"},
            }
            expected = {
                "runtime_revision": "a" * 40,
                "forge_revision": "b" * 40,
                "forge_step": "step0077",
                "guest_sha256": "c" * 64,
            }
            for name in LOCKS:
                lock = runtime / name
                lock.parent.mkdir(parents=True, exist_ok=True)
                lock.write_bytes(b"lock")
            cached = root / ".cache/validation-worker-targets" / ("a" * 40)
            (cached / "python-sources").mkdir(parents=True)
            (cached / "python-sources" / "old").write_bytes(b"cached blob")
            (cached / "target").mkdir()
            (cached / "target" / "marker").write_bytes(b"target")
            stale = runtime / "build/validation-worker"
            stale.mkdir(parents=True)
            (stale / "stale").write_bytes(b"not evidence")
            local = runtime / ".cache"

            def fresh_command(*args, **kwargs):
                self.assertFalse(stale.exists())
                self.assertEqual(
                    (local / "python-sources" / "old").read_bytes(), b"cached blob"
                )
                self.assertEqual(
                    (runtime / "target" / "marker").read_bytes(), b"target"
                )
                (local / "python-sources" / "new").write_bytes(b"new blob")
                stale.mkdir()
                binary = stale / NAME
                binary.write_bytes(b"fresh worker")
                manifest = {
                    "schema": 2,
                    "result": "passed",
                    "executable": NAME,
                    "executable_sha256": digest(binary),
                    "identity": expected,
                    "lock_sha256": [digest(runtime / name) for name in LOCKS],
                }
                (stale / "manifest.json").write_text(
                    json.dumps(manifest), encoding="utf-8"
                )

            self.assertEqual(build(root, runtime, identity, fresh_command), expected)
            self.assertEqual(
                (cached / "python-sources" / "new").read_bytes(), b"new blob"
            )
            self.assertEqual((cached / "target" / "marker").read_bytes(), b"target")
            self.assertEqual(
                (root / "target/debug" / NAME).read_bytes(), b"fresh worker"
            )
            self.assertFalse((cached / "manifest.json").exists())
            self.assertFalse((cached / NAME).exists())
