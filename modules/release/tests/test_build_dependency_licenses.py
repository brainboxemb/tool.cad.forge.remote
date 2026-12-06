"""Headless tests of exact lock admission and declared notice inventory."""

import hashlib
import tempfile
import unittest
from pathlib import Path

from buildctl.dependency_licenses import _verify_inputs, summarize_graph


class DependencyLicensesTests(unittest.TestCase):
    def test_graph_is_member_scoped_and_lock_bound(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)

            def package(name, source=None, license=None, license_file=None):
                path = root / name
                path.mkdir()
                (path / "Cargo.toml").write_text("", encoding="utf-8")
                return {
                    "id": name,
                    "name": name,
                    "version": "1.0.0",
                    "source": source,
                    "license": license,
                    "license_file": license_file,
                    "manifest_path": str(path / "Cargo.toml"),
                }

            app = package("app", license="MIT")
            dep = package("dep", "registry+fixture", license_file="LICENSE")
            ignored = package("unreachable")
            (root / "dep/LICENSE").write_bytes(b"fixture notice")
            (root / "dep/NOTICE").write_bytes(b"fixture attribution")
            metadata = {
                "packages": [app, dep, ignored],
                "workspace_members": ["app"],
                "resolve": {
                    "root": "app",
                    "nodes": [
                        {
                            "id": "app",
                            "features": ["desktop"],
                            "deps": [{"pkg": "dep"}],
                        },
                        {"id": "dep", "features": [], "deps": []},
                        {"id": "unreachable", "features": [], "deps": []},
                    ],
                },
            }
            locked = [
                {"name": "app", "version": "1.0.0"},
                {
                    "name": "dep",
                    "version": "1.0.0",
                    "source": "registry+fixture",
                    "checksum": "a" * 64,
                },
            ]
            rows = summarize_graph(metadata, locked, "app")
            self.assertEqual([row["name"] for row in rows], ["app", "dep"])
            self.assertEqual(rows[1]["declared_license_file"], "LICENSE")
            self.assertEqual(
                rows[1]["notice_files"],
                [
                    {
                        "path": "LICENSE",
                        "sha256": hashlib.sha256(b"fixture notice").hexdigest(),
                    },
                    {
                        "path": "NOTICE",
                        "sha256": hashlib.sha256(b"fixture attribution").hexdigest(),
                    },
                ],
            )
            self.assertEqual(rows[1]["checksum"], "a" * 64)
            self.assertNotIn(str(root), str(rows))
            with self.assertRaises(ValueError):
                summarize_graph(metadata, locked[:1], "app")
            dep["license_file"] = "../outside"
            (root / "outside").write_bytes(b"must not be read")
            rows = summarize_graph(metadata, locked, "app")
            self.assertNotIn("outside", [r["path"] for r in rows[1]["notice_files"]])

    def test_release_inputs_have_stable_checkout_bytes(self):
        attributes = Path(".gitattributes").read_text(encoding="utf-8")
        self.assertIn("* text=auto eol=lf", attributes)
        self.assertIn("/src/forge_reference/modeling.json -text", attributes)

    def test_working_input_changes_are_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "Cargo.lock"
            path.write_bytes(b"expected")
            files = {path: hashlib.sha256(b"expected").hexdigest()}
            _verify_inputs(files)
            path.write_bytes(b"changed")
            with self.assertRaises(ValueError):
                _verify_inputs(files)
