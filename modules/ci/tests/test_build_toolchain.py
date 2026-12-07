"""Toolchain cache isolation without Rustup or network access."""

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from buildctl.toolchain import configure, verify


class ToolchainTests(unittest.TestCase):
    def test_isolated_home(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "env"
            env = {
                "GITHUB_ACTIONS": "true",
                "RUNNER_TEMP": temp,
                "GITHUB_ENV": str(path),
            }
            home = configure(env)
            self.assertEqual(home, Path(temp) / "forge-rustup")
            self.assertTrue(home.is_dir())
            self.assertEqual(path.read_text(encoding="utf-8"), f"RUSTUP_HOME={home}\n")
            with self.assertRaises(FileExistsError):
                configure(env)
            with self.assertRaises(ValueError):
                configure({**env, "GITHUB_ACTIONS": "false"})

    def test_only_selected_toolchain(self):
        with tempfile.TemporaryDirectory() as temp:
            env = {
                "RUNNER_TEMP": temp,
                "RUSTUP_HOME": str(Path(temp) / "forge-rustup"),
                "BUILD_RUST_VERSION": "1.99.1",
            }
            with patch(
                "buildctl.toolchain.subprocess.check_output",
                side_effect=[
                    "1.99.1-x86_64-pc-windows-msvc (active, default)\n",
                    "rustc 1.99.1 (abc)\n",
                ],
            ):
                verify(env)
            with patch(
                "buildctl.toolchain.subprocess.check_output",
                return_value="stable-x86_64-pc-windows-msvc\n1.99.1-x86_64-pc-windows-msvc\n",
            ):
                with self.assertRaises(ValueError):
                    verify(env)
            with patch(
                "buildctl.toolchain.subprocess.check_output",
                side_effect=[
                    "1.99.1-x86_64-pc-windows-msvc\n",
                    "rustc 1.100.1 (def)\n",
                ],
            ):
                with self.assertRaises(ValueError):
                    verify(env)
