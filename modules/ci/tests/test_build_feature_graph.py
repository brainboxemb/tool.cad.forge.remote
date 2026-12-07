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
                    "runtime-unit",
                    "test",
                    "--no-default-features",
                    "--features",
                    "native-runtime",
                    "--lib",
                )

    def test_linked_feature_only_selected_for_explicit_candidate(self):
        self.assertEqual(self.build(["mcp-ui-build"])._mcp_features(), "incoming-mcp")
        self.assertEqual(
            self.build(["prepare-linked-validation", "mcp-ui-build"])._mcp_features(),
            "incoming-mcp,linked-validation",
        )

    def test_portable_assistant_uses_linked_validator(self):
        for extra, features in (
            ([], "incoming-mcp,linked-validation"),
            (
                ["prepare-wasm-preview"],
                "incoming-mcp,linked-validation,wasm-run-preview",
            ),
        ):
            actions = [
                "prepare-linked-validation",
                "runtime",
                "desktop-build",
                "assistant-preview-linux",
                *extra,
            ]
            self.assertEqual(
                self.build(actions)._assistant_features(), ("--features", features)
            )
        with self.assertRaisesRegex(ValueError, "require linked"):
            self.build(["assistant-preview-linux"])._assistant_features()
