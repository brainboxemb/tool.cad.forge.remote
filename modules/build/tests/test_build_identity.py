"""Cargo metadata is authoritative for standalone and inherited package versions."""

import tempfile
import unittest
from pathlib import Path

from buildctl.identity import package_version


class PackageVersionTests(unittest.TestCase):
    def test_standalone_and_workspace_versions(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            path = root / "Cargo.toml"
            for manifest in (
                '[package]\nversion = "0.1.0"\n',
                '[package]\nversion.workspace = true\n[workspace.package]\nversion = "0.1.0"\n',
            ):
                path.write_text(manifest, encoding="utf-8")
                self.assertEqual(package_version(root), "0.1.0")

    def test_missing_or_invalid_inheritance_fails_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            path = root / "Cargo.toml"
            for manifest in (
                "[package]\nversion.workspace = true\n",
                "[package]\nversion.workspace = false\n",
                "[package]\nversion = 1\n",
                '[package]\nversion = ""\n',
            ):
                path.write_text(manifest, encoding="utf-8")
                with self.assertRaises(ValueError):
                    package_version(root)
