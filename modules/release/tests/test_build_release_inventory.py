"""Exercise immutable source inventory without Cargo, CAD or a runtime checkout."""

import hashlib
import subprocess
import tempfile
import unittest
from pathlib import Path

from buildctl.release_inventory import describe, inventory

ROOT = Path(__file__).resolve().parents[3]
REVISION = "a" * 40


class ReleaseInventoryTests(unittest.TestCase):
    def test_exact_repository_inventory_and_distinct_test_lock(self):
        revision = subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
        ).strip()
        result = inventory(ROOT, revision)
        self.assertEqual(result, inventory(ROOT, revision))
        self.assertEqual(result["kind"], "source-inventory")
        self.assertEqual(result["remote_revision"], revision)
        self.assertEqual(result["application"]["name"], "forge-cad-remote")
        self.assertEqual(result["workspace"]["lock"], "Cargo.lock")
        test_only = result["qualification_only"][0]
        self.assertEqual(test_only["lock"], "tests/wasm-cad/Cargo.lock")
        self.assertEqual(test_only["package"]["name"], "forge-wasm-cad-qualification")
        self.assertNotEqual(
            test_only["lock_sha256"], result["workspace"]["lock_sha256"]
        )
        data = subprocess.check_output(
            ["git", "show", f"{revision}:Cargo.lock"], cwd=ROOT
        )
        self.assertEqual(
            result["workspace"]["lock_sha256"], hashlib.sha256(data).hexdigest()
        )
        self.assertNotIn(
            "forge-wasm-cad-qualification",
            {p["name"] for p in result["workspace"]["locked_packages"]},
        )
        for invalid in ("HEAD", "a" * 12, "0" * 40):
            with self.assertRaises((ValueError, subprocess.CalledProcessError)):
                inventory(ROOT, invalid)

    def test_metadata_inheritance_and_reject_mismatch(self):
        def read(path):
            return (ROOT / path).read_bytes()

        baseline = describe(REVISION, read)
        app = baseline["application"]
        for manifest in (
            f'[package]\nname = "{app["name"]}"\nversion = "{app["version"]}"\nlicense = "MIT"\n',
            f'[package]\nname = "{app["name"]}"\nversion.workspace = true\nlicense.workspace = true\n'
            f'[workspace.package]\nversion = "{app["version"]}"\nlicense = "MIT"\n',
        ):
            result = describe(
                REVISION, lambda p: manifest.encode() if p == "Cargo.toml" else read(p)
            )
            self.assertEqual(result["application"], app)
        for manifest in (
            '[package]\nname="forge-cad-remote"\nversion.workspace=true\nlicense="MIT"\n',
            '[package]\nname="forge-cad-remote"\nversion="99.0.0"\nlicense="MIT"\n',
        ):
            with self.assertRaises(ValueError):
                describe(
                    REVISION,
                    lambda p: manifest.encode() if p == "Cargo.toml" else read(p),
                )
        manifest = read("tests/wasm-cad/Cargo.toml")
        lock = read("tests/wasm-cad/Cargo.lock")
        revision = baseline["runtime"]["revision"].encode()
        for path, data in (
            ("tests/wasm-cad/Cargo.toml", manifest),
            ("tests/wasm-cad/Cargo.lock", lock),
        ):
            with self.assertRaises(ValueError):
                describe(
                    REVISION,
                    lambda p: data.replace(revision, b"0" * 40)
                    if p == path
                    else read(p),
                )
        original = read("ci.yml")
        with self.assertRaises(ValueError):
            describe(
                REVISION,
                lambda p: original.replace(
                    baseline["runtime"]["revision"].encode(), b"dev"
                )
                if p == "ci.yml"
                else read(p),
            )

    def test_dirty_working_inputs_do_not_change_exact_git_inventory(self):
        from buildctl.release_inventory import INPUTS

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)

            def git(*args):
                return subprocess.check_output(
                    ["git", *args], cwd=root, text=True
                ).strip()

            git("init", "-q")
            git("config", "user.email", "fixture@example.invalid")
            git("config", "user.name", "Fixture")
            for name in (
                *INPUTS,
                "Cargo.lock",
                "tests/wasm-cad/Cargo.toml",
                "tests/wasm-cad/Cargo.lock",
            ):
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes((ROOT / name).read_bytes())
            git("add", "-A")
            git("commit", "-qm", "fixture")
            revision = git("rev-parse", "HEAD")
            original = inventory(root, revision)
            (root / "Cargo.toml").write_text("dirty", encoding="utf-8")
            (root / "Cargo.lock").unlink()
            (root / "ci.yml").write_text("dirty", encoding="utf-8")
            self.assertEqual(original, inventory(root, revision))
