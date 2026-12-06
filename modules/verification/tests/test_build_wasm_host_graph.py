"""Verify the exact reachable host graph in an independent Cargo Git consumer."""

import io
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest.mock import patch

from buildctl import wasm_cad
from buildctl.wasm_cad import HOST_PACKAGE, compare_host_graphs, host_identities


class HostGraphTests(unittest.TestCase):
    def test_graph_uses_reachable_host_packages_only(self):
        with tempfile.TemporaryDirectory() as directory:
            lock = Path(directory) / "Cargo.lock"
            source = (
                "git+https://example.invalid/runtime?rev=" + "a" * 40 + "#" + "a" * 40
            )
            external = "registry+https://github.com/rust-lang/crates.io-index"
            checksum = "b" * 64
            lock.write_text(
                f'[[package]]\nname = "{HOST_PACKAGE}"\nversion = "0.1.0"\nsource = "{source}"\n'
                f'[[package]]\nname = "dep"\nversion = "1.0.0"\nsource = "{external}"\nchecksum = "{checksum}"\n'
                '[[package]]\nname = "unreachable"\nversion = "1.0.0"\n',
                encoding="utf-8",
            )
            metadata = {
                "packages": [
                    {
                        "id": "host",
                        "name": HOST_PACKAGE,
                        "version": "0.1.0",
                        "source": source,
                    },
                    {
                        "id": "dep",
                        "name": "dep",
                        "version": "1.0.0",
                        "source": external,
                    },
                    {
                        "id": "other",
                        "name": "unreachable",
                        "version": "1.0.0",
                        "source": None,
                    },
                ],
                "resolve": {
                    "nodes": [
                        {"id": "host", "deps": [{"pkg": "dep"}]},
                        {"id": "dep", "deps": []},
                        {"id": "other", "deps": []},
                    ]
                },
            }
            self.assertEqual(
                host_identities(metadata, lock, source),
                {("dep", "1.0.0", external, checksum)},
            )
            with self.assertRaises(ValueError):
                host_identities(metadata, lock, None)
            metadata["resolve"]["nodes"][0]["deps"].append({"pkg": "other"})
            with self.assertRaises(ValueError):
                host_identities(metadata, lock, source)
            metadata["resolve"]["nodes"][0]["deps"].pop()
            metadata["packages"][1]["version"] = "2.0.0"
            with self.assertRaises(ValueError):
                host_identities(metadata, lock, source)

    def test_workspace_feature_union_is_reported_not_forced(self):
        common = ("dep", "1.0", "registry+fixture", "a" * 64)
        optional = ("optional", "1.0", "registry+fixture", "b" * 64)
        wrong = ("dep", "2.0", "registry+fixture", "c" * 64)
        self.assertEqual(
            compare_host_graphs({common, optional}, {common}),
            {
                "actual_packages": 1,
                "workspace_packages": 2,
                "workspace_only": [list(optional)],
            },
        )
        for graph in ({common, wrong}, set()):
            with self.assertRaises(ValueError):
                compare_host_graphs({common, optional}, graph)

    def test_explicit_lock_refresh_uses_qualified_seed_and_rolls_back(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            runtime = root / "runtime"
            qualification = root / "qualification"
            output = root / "output"
            for folder in (runtime, qualification, output):
                folder.mkdir()
            (runtime / "Cargo.lock").write_bytes(b"qualified upstream")
            lock = qualification / "Cargo.lock"
            lock.write_bytes(b"previous candidate")
            with (
                patch.multiple(
                    wasm_cad,
                    ROOT=root,
                    RUNTIME=runtime,
                    QUALIFICATION=qualification,
                    OUTPUT=output,
                    LOCK=lock,
                ),
                patch.object(wasm_cad.subprocess, "run") as cargo,
                patch.object(wasm_cad, "verify_lock") as verify,
                redirect_stdout(io.StringIO()),
            ):
                with self.assertRaisesRegex(ValueError, "no implicit refresh"):
                    wasm_cad.lock()
                self.assertEqual(lock.read_bytes(), b"previous candidate")
                cargo.assert_not_called()

                def resolve(*args, **kwargs):
                    if "--locked" in args[0]:
                        self.assertEqual(lock.read_bytes(), b"generated")
                    else:
                        self.assertEqual(lock.read_bytes(), b"previous candidate")
                        lock.write_bytes(b"generated")

                cargo.side_effect = resolve
                verify.side_effect = ValueError("unqualified graph")
                with self.assertRaisesRegex(ValueError, "unqualified graph"):
                    wasm_cad.lock(refresh=True)
                self.assertEqual(lock.read_bytes(), b"previous candidate")
                self.assertFalse((output / "wasm-cad-Cargo.lock").exists())
                verify.side_effect = None
                wasm_cad.lock(refresh=True)
                self.assertEqual(lock.read_bytes(), b"generated")
                self.assertEqual(
                    (output / "wasm-cad-Cargo.lock").read_bytes(), b"generated"
                )
                self.assertEqual(
                    (runtime / "Cargo.lock").read_bytes(), b"qualified upstream"
                )
                # Bootstrap still uses the independently qualified upstream seed.
                lock.unlink()

                def bootstrap(*args, **kwargs):
                    if "--locked" in args[0]:
                        self.assertEqual(lock.read_bytes(), b"generated bootstrap")
                    else:
                        self.assertEqual(lock.read_bytes(), b"qualified upstream")
                        lock.write_bytes(b"generated bootstrap")

                cargo.side_effect = bootstrap
                wasm_cad.lock()
                self.assertEqual(lock.read_bytes(), b"generated bootstrap")
                self.assertEqual(
                    (output / "wasm-cad-Cargo.lock").read_bytes(),
                    b"generated bootstrap",
                )
                self.assertEqual(
                    (runtime / "Cargo.lock").read_bytes(), b"qualified upstream"
                )
