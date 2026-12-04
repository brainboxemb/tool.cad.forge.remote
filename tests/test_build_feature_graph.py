"""Preserve isolation while sharing the combined desktop dependency graph."""
import unittest
from unittest.mock import Mock
from buildctl.runner import Build


class FeatureGraphTests(unittest.TestCase):
    def build(self, actions):
        build = Build.__new__(Build)
        build.actions = actions
        build._cargo = Mock()
        return build

    def test_full_runtime_uses_desktop_graph(self):
        build = self.build(["runtime", "desktop-build"])
        build.runtime()
        build._cargo.assert_called_once_with("runtime-unit", "test", "--lib")

    def test_standalone_runtime_stays_headless(self):
        for actions in (["runtime"], ["runtime", "worker-build"]):
            with self.subTest(actions=actions):
                build = self.build(actions)
                build.runtime()
                build._cargo.assert_called_once_with(
                    "runtime-unit", "test", "--no-default-features", "--features", "native-runtime", "--lib")
