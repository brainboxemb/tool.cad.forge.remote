"""Shared runner selection and package provisioning tests."""

import unittest
from pathlib import Path
from unittest.mock import Mock, call, patch

from buildctl.ci_support import ci_profile, dispatch_profile, prepare_runner
from buildctl.runner import Build


class DispatchTests(unittest.TestCase):
    config = {
        "selected_profile": "preview",
        "profiles": {
            "fast": {"platforms": ["linux"]},
            "preview": {
                "platforms": ["linux", "windows"],
                "secondary_profile": "platform",
            },
            "platform": {"platforms": ["linux"]},
        },
    }

    def test_extended_selection_is_not_a_pr_override(self):
        config = {**self.config, "extended_profile": "preview"}
        self.assertEqual(ci_profile(config, "", False), "preview")
        self.assertEqual(ci_profile(config, "fast", False), "fast")
        self.assertEqual(ci_profile(config, "", True), "preview")
        with self.assertRaises(ValueError):
            ci_profile(config, "fast", True)
        with self.assertRaises(ValueError):
            ci_profile(self.config, "", True)

    def test_explicit_windows(self):
        with patch("buildctl.ci_support.platform.system", return_value="Windows"):
            self.assertEqual(
                dispatch_profile(self.config, "", "windows-latest"), "platform"
            )
            self.assertEqual(
                dispatch_profile(self.config, "platform", "windows-latest"), "platform"
            )
            with self.assertRaises(ValueError):
                dispatch_profile(self.config, "fast", "windows-latest")

    def test_linux_and_configured(self):
        with patch("buildctl.ci_support.platform.system", return_value="Linux"):
            self.assertEqual(dispatch_profile(self.config, "", ""), "preview")
            self.assertEqual(
                dispatch_profile(self.config, "", "ubuntu-latest"), "preview"
            )
            with self.assertRaises(ValueError):
                dispatch_profile(self.config, "", "windows-latest")

    def test_private_cad_platform_dispatch(self):
        for system, private_only in (("Linux", True), ("Windows", False)):
            with (
                self.subTest(system=system),
                patch("buildctl.runner.platform.system", return_value=system),
            ):
                build = Mock()
                Build.wasm_cad_private_test(build)
                build.wasm_cad_test.assert_called_once_with(private_only=private_only)
        with patch("buildctl.runner.platform.system", return_value="Darwin"):
            build = Mock()
            with self.assertRaises(ValueError):
                Build.wasm_cad_private_test(build)
            build.wasm_cad_test.assert_not_called()

    def test_private_cad_builds_only_unified_guest(self):
        for private_only in (True, False):
            with (
                self.subTest(private_only=private_only),
                patch("buildctl.runner.platform.system", return_value="Linux"),
                patch.object(Path, "rglob", return_value=[Path("solidcraft-cli")]),
                patch.object(Path, "is_file", return_value=True),
                patch(
                    "buildctl.runner.validation_package.build_unified_guest"
                ) as guest,
            ):
                build = Mock()
                build.wasm_identity = None
                build.config = {"toolchain": {"solidcraft": "fixture"}}
                Build.wasm_cad_test(build, private_only=private_only)
                guest.assert_called_once()
                self.assertEqual(
                    build._prepare_wasm_guests.call_count, int(not private_only)
                )
                self.assertEqual(
                    build._command.call_args.args[-2],
                    "private" if private_only else "test",
                )

    def test_only_missing_packages(self):
        config = {
            "runner": {
                "linux_packages": [{"actions": ["build"], "packages": ["a", "b", "a"]}]
            }
        }
        with (
            patch("buildctl.ci_support.platform.system", return_value="Linux"),
            patch("buildctl.ci_support.subprocess.run") as run,
        ):
            run.side_effect = [
                Mock(returncode=0, stdout="installed"),
                Mock(returncode=1, stdout=""),
                Mock(),
                Mock(),
            ]
            prepare_runner(config, {"actions": ["build"]})
            apt = [
                "sudo",
                "apt-get",
                "-o",
                "Acquire::Retries=2",
                "-o",
                "Acquire::http::Timeout=30",
                "-o",
                "Acquire::https::Timeout=30",
            ]
            self.assertEqual(
                run.call_args_list[-2:],
                [
                    call([*apt, "update"], check=True),
                    call(
                        [*apt, "install", "-y", "--no-install-recommends", "b"],
                        check=True,
                    ),
                ],
            )
        with (
            patch("buildctl.ci_support.platform.system", return_value="Linux"),
            patch("buildctl.ci_support.subprocess.run") as run,
        ):
            run.return_value = Mock(returncode=0, stdout="installed")
            prepare_runner(config, {"actions": ["build"]})
            self.assertEqual(run.call_count, 2)
