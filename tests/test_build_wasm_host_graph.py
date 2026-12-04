"""Verify the exact reachable host graph in an independent Cargo Git consumer."""
from pathlib import Path
import tempfile
import unittest

from buildctl.wasm_cad import host_identities, HOST_PACKAGE


class HostGraphTests(unittest.TestCase):
    def test_graph_uses_reachable_host_packages_only(self):
        with tempfile.TemporaryDirectory() as directory:
            lock = Path(directory) / "Cargo.lock"
            source = "git+https://example.invalid/runtime?rev=" + "a"*40 + "#" + "a"*40
            external = "registry+https://github.com/rust-lang/crates.io-index"
            checksum = "b"*64
            lock.write_text(
                f'[[package]]\nname = "{HOST_PACKAGE}"\nversion = "0.1.0"\nsource = "{source}"\n'
                f'[[package]]\nname = "dep"\nversion = "1.0.0"\nsource = "{external}"\nchecksum = "{checksum}"\n'
                '[[package]]\nname = "unreachable"\nversion = "1.0.0"\n', encoding="utf-8")
            metadata = {
                "packages": [
                    {"id": "host", "name": HOST_PACKAGE, "version": "0.1.0", "source": source},
                    {"id": "dep", "name": "dep", "version": "1.0.0", "source": external},
                    {"id": "other", "name": "unreachable", "version": "1.0.0", "source": None},
                ],
                "resolve": {"nodes": [
                    {"id": "host", "deps": [{"pkg": "dep"}]},
                    {"id": "dep", "deps": []},
                    {"id": "other", "deps": []},
                ]},
            }
            self.assertEqual(host_identities(metadata, lock, source),
                             {("dep", "1.0.0", external, checksum)})
            with self.assertRaises(ValueError):
                host_identities(metadata, lock, None)
            metadata["resolve"]["nodes"][0]["deps"].append({"pkg": "other"})
            with self.assertRaises(ValueError):
                host_identities(metadata, lock, source)
            metadata["resolve"]["nodes"][0]["deps"].pop()
            metadata["packages"][1]["version"] = "2.0.0"
            with self.assertRaises(ValueError):
                host_identities(metadata, lock, source)
