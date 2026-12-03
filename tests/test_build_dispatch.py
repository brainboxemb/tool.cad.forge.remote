"""Shared runner selection and package provisioning tests."""
import unittest
from unittest.mock import patch, call, Mock
from buildctl.ci_support import dispatch_profile, prepare_runner


class DispatchTests(unittest.TestCase):
    config = {"selected_profile": "preview", "profiles": {
        "fast": {"platforms": ["linux"]},
        "preview": {"platforms": ["linux", "windows"], "secondary_profile": "platform"},
        "platform": {"platforms": ["linux"]},
    }}

    def test_explicit_windows(self):
        with patch("buildctl.ci_support.platform.system", return_value="Windows"):
            self.assertEqual(dispatch_profile(self.config, "", "windows-latest"), "platform")
            self.assertEqual(dispatch_profile(self.config, "platform", "windows-latest"), "platform")
            with self.assertRaises(ValueError):
                dispatch_profile(self.config, "fast", "windows-latest")

    def test_linux_and_configured(self):
        with patch("buildctl.ci_support.platform.system", return_value="Linux"):
            self.assertEqual(dispatch_profile(self.config, "", ""), "preview")
            self.assertEqual(dispatch_profile(self.config, "", "ubuntu-latest"), "preview")
            with self.assertRaises(ValueError):
                dispatch_profile(self.config, "", "windows-latest")

    def test_only_missing_packages(self):
        config = {"runner": {"linux_packages": [{"actions": ["build"], "packages": ["a", "b", "a"]}]}}
        with patch("buildctl.ci_support.platform.system", return_value="Linux"), patch("buildctl.ci_support.subprocess.run") as run:
            run.side_effect = [Mock(returncode=0, stdout="installed"), Mock(returncode=1, stdout=""), Mock(), Mock()]
            prepare_runner(config, {"actions": ["build"]})
            self.assertEqual(run.call_args_list[-2:], [call(["sudo", "apt-get", "update"], check=True), call(["sudo", "apt-get", "install", "-y", "b"], check=True)])
        with patch("buildctl.ci_support.platform.system", return_value="Linux"), patch("buildctl.ci_support.subprocess.run") as run:
            run.return_value = Mock(returncode=0, stdout="installed")
            prepare_runner(config, {"actions": ["build"]})
            self.assertEqual(run.call_count, 2)
