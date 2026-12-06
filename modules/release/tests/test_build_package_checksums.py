"""Independent portable checksum tests; no GUI, CAD or Rust build."""
import hashlib
from pathlib import Path
import tempfile
import unittest

from buildctl import package_checksums


class PackageChecksumTests(unittest.TestCase):
    def test_exact_sorted_inventory_and_modified_missing_extra_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "examples").mkdir()
            (root / "z file.txt").write_bytes(b"last")
            (root / "examples/a.py").write_bytes(b"example")
            (root / "manifest.json").write_bytes(b"identity")
            checksum = package_checksums.write(root)
            expected = "".join(f"{hashlib.sha256(data).hexdigest()}  {name}\n"
                               for name, data in [("examples/a.py", b"example"),
                                                  ("manifest.json", b"identity"),
                                                  ("z file.txt", b"last")])
            self.assertEqual(checksum.read_bytes(), expected.encode())
            with self.assertRaises(ValueError):
                package_checksums.write(root)
            path = root / "z file.txt"
            path.write_bytes(b"changed")
            with self.assertRaises(ValueError):
                package_checksums.verify(root)
            path.unlink()
            with self.assertRaises(ValueError):
                package_checksums.verify(root)
            path.write_bytes(b"last")
            package_checksums.verify(root)
            extra = root / "extra"
            extra.write_bytes(b"unexpected")
            with self.assertRaises(ValueError):
                package_checksums.verify(root)
            extra.unlink()
            checksum.unlink()
            with self.assertRaises(ValueError):
                package_checksums.verify(root)

    def test_empty_and_reserved_case_insensitive_name_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            with self.assertRaises(ValueError):
                package_checksums.write(root)
            (root / "sha256sums").write_text("reserved", encoding="utf-8")
            (root / "file").write_bytes(b"fixture")
            with self.assertRaises(ValueError):
                package_checksums.write(root)

    def test_symlink_cannot_hash_external_file(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            outside = root / "outside"
            outside.write_bytes(b"private fixture")
            package = root / "package"
            package.mkdir()
            try:
                (package / "link").symlink_to(outside)
            except OSError:
                self.skipTest("symlink creation unavailable on this host")
            with self.assertRaises(ValueError):
                package_checksums.write(package)
