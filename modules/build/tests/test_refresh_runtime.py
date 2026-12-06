"""Test the pin transaction with real Git worktrees and a Cargo stand-in."""

import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import yaml

from buildctl import refresh_runtime as refresh


class RuntimeRefreshTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name) / "remote"
        self.root.mkdir()
        self.git("init", "-q")
        self.git("config", "user.email", "fixture@example.invalid")
        self.git("config", "user.name", "Fixture")
        self.old = "a" * 40
        self.new = "b" * 40
        self.write(".gitignore", ".deps/\n")
        self.write(
            "ci.yml",
            f"shared_runtime:\n  repository: {refresh.REPOSITORY}\n"
            f"  revision: {self.old}\n",
        )
        self.write(
            "Cargo.toml",
            '[workspace.dependencies]\nforge-wasm-host = { package = "'
            + refresh.HOST
            + f'", git = "{refresh.URL}", rev = "{self.old}" }}\n',
        )
        self.write(
            "tests/wasm-cad/Cargo.toml",
            f'[dependencies]\n{refresh.HOST} = {{ git = "{refresh.URL}", '
            f'rev = "{self.old}" }}\n',
        )
        lock = (
            'version = 4\n\n[[package]]\nname = "forge-wasmtime-probe"\n'
            'version = "0.1.0"\n'
            f'source = "git+{refresh.URL}?rev={self.old}#{self.old}"\n'
            '\n[[package]]\nname = "unrelated"\nversion = "1.0.0"\n'
            'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
            'checksum = "fixture-checksum"\n'
        )
        for name in refresh.LOCKS:
            self.write(name, lock)
        self.commit()
        self.before = self.files()
        self.write(".deps/forge-runtime/user-file.txt", "do not remove")
        self.cargo_calls = []

    def git(self, *args):
        return subprocess.check_output(
            ["git", "-C", str(self.root), *args],
            text=True,
            stderr=subprocess.DEVNULL,
        ).strip()

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-qm", "fixture")

    def write(self, name, content):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")

    def files(self):
        return {name: (self.root / name).read_bytes() for name in refresh.FILES}

    def cargo(self, work, *args):
        self.assertNotEqual(work, self.root)
        self.cargo_calls.append(args)
        manifest = args[args.index("--manifest-path") + 1]
        if args[0] == "update":
            self.assertEqual(args[-2:], ("--package", refresh.HOST))
            spec = yaml.safe_load((work / "ci.yml").read_text())["shared_runtime"]
            lock = (work / manifest).with_name("Cargo.lock")
            lock.write_bytes(
                lock.read_bytes().replace(self.old.encode(), spec["revision"].encode())
            )
        else:
            self.assertEqual(
                args[:4], ("metadata", "--locked", "--format-version", "1")
            )

    def prepare(self, apply=False, cargo=None):
        with (
            patch.object(refresh, "checkout", return_value=Path("isolated-runtime")),
            patch.object(refresh, "check_lock", return_value="verified"),
            patch.object(refresh, "_cargo", side_effect=cargo or self.cargo),
        ):
            return refresh.prepare(self.root, self.new, apply)

    def test_same_revision_is_checked_noop(self):
        with patch.object(refresh, "_cargo") as cargo:
            result = refresh.prepare(self.root, self.old, True)
        self.assertEqual(result["status"], "unchanged")
        cargo.assert_not_called()
        self.assertEqual(self.files(), self.before)

    def test_preview_keeps_caller_clean(self):
        result = self.prepare()
        self.assertEqual(result["status"], "candidate")
        self.assertIn(self.new, result["diff"])
        self.assertEqual(self.files(), self.before)
        self.assertEqual(self.git("status", "--porcelain"), "")
        self.assertEqual(len(self.cargo_calls), 4)
        self.assertEqual(
            self.git("worktree", "list", "--porcelain").count("worktree "), 1
        )

    def test_apply_changes_only_five_files_and_preserves_checkout(self):
        result = self.prepare(True)
        self.assertEqual(result["status"], "applied")
        self.assertEqual(
            set(self.git("diff", "--name-only").splitlines()), set(refresh.FILES)
        )
        self.assertTrue(
            all(self.new.encode() in data for data in self.files().values())
        )
        self.assertEqual(
            (self.root / ".deps/forge-runtime/user-file.txt").read_text(),
            "do not remove",
        )

    def test_dirty_inputs_rejected(self):
        self.write("Cargo.toml", "dirty")
        with self.assertRaisesRegex(ValueError, "pending changes"):
            self.prepare()

    def test_inconsistent_pin_rejected(self):
        self.write(
            "tests/wasm-cad/Cargo.toml",
            self.before["tests/wasm-cad/Cargo.toml"]
            .decode()
            .replace(self.old, self.new),
        )
        self.commit()
        with self.assertRaisesRegex(ValueError, "manifest pins"):
            self.prepare()

    def test_unrelated_dependency_change_rejected(self):
        def changed(work, *args):
            self.cargo(work, *args)
            if args[0] == "update":
                lock = (work / args[args.index("--manifest-path") + 1]).with_name(
                    "Cargo.lock"
                )
                lock.write_bytes(lock.read_bytes().replace(b"1.0.0", b"2.0.0"))

        with self.assertRaisesRegex(ValueError, "unrelated dependency changes"):
            self.prepare(True, changed)
        self.assertEqual(self.files(), self.before)

    def test_cargo_failure_leaves_caller_unchanged(self):
        def failed(work, *args):
            self.cargo(work, *args)
            raise subprocess.CalledProcessError(1, ["cargo", *args])

        with self.assertRaises(subprocess.CalledProcessError):
            self.prepare(True, failed)
        self.assertEqual(self.files(), self.before)
        self.assertEqual(self.git("status", "--porcelain"), "")
        self.assertEqual(
            self.git("worktree", "list", "--porcelain").count("worktree "), 1
        )

    def test_cargo_cannot_change_other_manifest_content(self):
        def changed(work, *args):
            self.cargo(work, *args)
            if args[0] == "update":
                manifest = work / "Cargo.toml"
                manifest.write_bytes(manifest.read_bytes() + b"\n# unrelated\n")

        with self.assertRaisesRegex(ValueError, "changed a prepared manifest"):
            self.prepare(True, changed)
        self.assertEqual(self.files(), self.before)

    def test_caller_head_change_rejected_even_when_five_files_match(self):
        def changed(work, *args):
            self.cargo(work, *args)
            if len(self.cargo_calls) == 1:
                self.write("README.md", "concurrent committed change")
                self.commit()

        with self.assertRaisesRegex(ValueError, "Caller inputs changed"):
            self.prepare(True, changed)
        self.assertEqual(self.files(), self.before)

    def test_unrelated_checksum_change_rejected(self):
        def changed(work, *args):
            self.cargo(work, *args)
            if args[0] == "update":
                lock = (work / args[args.index("--manifest-path") + 1]).with_name(
                    "Cargo.lock"
                )
                lock.write_bytes(
                    lock.read_bytes().replace(b"fixture-checksum", b"changed-checksum")
                )

        with self.assertRaisesRegex(ValueError, "unrelated dependency changes"):
            self.prepare(True, changed)
        self.assertEqual(self.files(), self.before)
