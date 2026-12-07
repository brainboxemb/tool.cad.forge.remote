"""Build-controller tests without Rust, CAD or display."""

import copy
import unittest
from pathlib import Path
from unittest.mock import patch

from buildctl.plan import load_config, resolve, select


class PlanTests(unittest.TestCase):
    def setUp(self):
        self.config = load_config(Path("build.yml"))

    def actions(self, profile):
        return resolve(
            self.config["actions"], self.config["profiles"][profile]["actions"]
        )

    def test_default_is_small(self):
        self.assertEqual(select(self.config), self.config["selected_profile"])
        self.assertEqual(self.config["default_profile"], "fast")
        self.assertEqual(
            self.actions("fast"),
            ["validate", "prepare-runtime", "dependencies", "unit", "stub"],
        )
        self.assertEqual(self.config["profiles"]["fast"]["platforms"], ["linux"])

    def test_python_style_is_isolated(self):
        self.assertEqual(self.actions("python-style"), ["python-style"])
        self.assertNotIn("python-style", self.config["runner"]["rust_actions"])
        self.assertEqual(
            self.config["profiles"]["python-style"]["platforms"], ["linux"]
        )

    def test_dependency_license_inventory_uses_metadata_not_builds(self):
        for profile in ("dependency-licenses", "dependency-licenses-platform"):
            self.assertEqual(
                self.actions(profile),
                ["validate", "prepare-runtime", "dependencies", "dependency-licenses"],
            )
        self.assertEqual(
            self.config["profiles"]["dependency-licenses"]["platforms"],
            ["linux", "windows"],
        )
        self.assertNotIn("dependency-licenses", self.actions("fast"))

    def test_release_inventory_is_python_only(self):
        self.assertEqual(
            self.actions("release-inventory"), ["validate", "release-inventory"]
        )
        self.assertFalse(
            set(self.actions("release-inventory")).intersection(
                self.config["runner"]["rust_actions"]
            )
        )
        self.assertNotIn("release-inventory", self.actions("fast"))

    def test_profile_selection(self):
        self.assertEqual(select(self.config, "native"), "native")
        self.assertEqual(select(self.config, "ui"), "ui")
        self.assertEqual(select(self.config), self.config["selected_profile"])
        with self.assertRaises(ValueError):
            select(self.config, "unknown")

    def test_isolation(self):
        self.assertNotIn("host", self.actions("ui"))
        self.assertNotIn("refresh-lock", self.actions("fast"))
        self.assertEqual(
            self.config["profiles"]["preview"]["platforms"], ["linux", "windows"]
        )
        self.assertNotIn("prepare-forge", self.actions("ui"))
        self.assertNotIn("desktop-build", self.actions("native"))
        self.assertNotIn("host", self.actions("runtime"))
        self.assertNotIn("desktop-e2e", self.actions("platform"))
        self.assertEqual(
            self.config["profiles"]["qualify"]["platforms"],
            ["linux", "windows", "macos"],
        )

    def test_retired_sdk_probe_has_no_active_build_profile(self):
        for name in ("mcp-sdk-lock", "mcp-sdk"):
            self.assertNotIn(name, self.config["profiles"])
        for name in ("mcp-sdk-lock", "mcp-sdk-probe"):
            self.assertNotIn(name, self.config["actions"])
        self.assertIn("mcp-ui-test", self.actions("mcp-ui"))
        self.assertIn("assistant-preview-linux", self.actions("assistant-preview"))
        self.assertFalse(Path("experiments/mcp-sdk").exists())
        self.assertFalse(Path("modules/ci/src/buildctl/mcp_sdk.py").exists())

    def test_incoming_mcp_is_opt_in(self):
        self.assertEqual(
            self.actions("mcp-dependency-refresh"),
            ["validate", "prepare-runtime", "mcp-dependency-refresh"],
        )
        self.assertEqual(
            self.actions("mcp-ui"),
            [
                "validate",
                "prepare-runtime",
                "dependencies",
                "unit",
                "stub",
                "mcp-ui-build",
                "mcp-ui-test",
            ],
        )
        self.assertEqual(
            self.config["profiles"]["mcp-cross"]["platforms"], ["linux", "windows"]
        )
        self.assertEqual(
            self.config["profiles"]["mcp-cross"]["secondary_profile"], "mcp-win"
        )
        self.assertEqual(
            self.actions("mcp-win")[-2:], ["mcp-ui-build", "mcp-windows-test"]
        )
        for profile in ("fast", "ui", "runtime", "preview", "qualify"):
            self.assertNotIn("mcp-ui-build", self.actions(profile))
            self.assertNotIn("mcp-windows-test", self.actions(profile))

    def test_assistant_preview_isolated_and_ordered(self):
        self.assertEqual(
            self.config["profiles"]["assistant-preview"]["platforms"],
            ["linux", "windows"],
        )
        self.assertEqual(
            self.actions("assistant-preview")[-4:],
            [
                "desktop-e2e",
                "assistant-preview-linux",
                "linked-validation-acceptance",
                "package-assistant-preview",
            ],
        )
        self.assertEqual(
            self.actions("assistant-preview-win")[-4:],
            [
                "desktop-native",
                "assistant-preview-windows",
                "linked-validation-acceptance",
                "package-assistant-preview",
            ],
        )
        for profile in ("fast", "consumer", "preview", "qualify"):
            self.assertNotIn("package-assistant-preview", self.actions(profile))

    def test_integrated_preview_uses_one_exact_desktop_and_actual_editor_gate(self):
        for profile, gate in (
            ("integrated-preview", "wasm-cad-test"),
            ("integrated-preview-win", "wasm-cad-windows-editor-test"),
        ):
            actions = self.actions(profile)
            required = (
                "prepare-linked-validation",
                "prepare-wasm-preview",
                "desktop-build",
                "desktop-native",
                "linked-validation-acceptance",
                gate,
                "package-assistant-preview",
            )
            positions = [actions.index(action) for action in required]
            self.assertEqual(positions, sorted(positions))
            self.assertEqual(actions.count("desktop-build"), 1)
            self.assertNotIn("wasm-cad-private-test", actions)
        self.assertNotIn("prepare-wasm-preview", self.actions("assistant-preview"))
        self.assertNotIn("prepare-wasm-preview", self.actions("fast"))

    def test_private_wasm_cad_profile_never_builds_editor(self):
        actions = self.actions("wasm-cad-private")
        self.assertIn("wasm-cad-private-test", actions)
        self.assertNotIn("desktop-build", actions)
        self.assertNotIn("ui-build", actions)
        self.assertNotIn("package-preview", actions)
        self.assertNotIn("package-assistant-preview", actions)
        broken = copy.deepcopy(self.config)
        broken["profiles"]["integrated-preview"]["actions"].append(
            "wasm-cad-private-test"
        )
        with patch("buildctl.plan.read_config", return_value=broken):
            with self.assertRaisesRegex(ValueError, "must not build the editor"):
                load_config(Path("build.yml"))

    def test_validation_profile_avoids_native_geometry(self):
        for profile in ("validation-cross", "validation-win"):
            actions = self.actions(profile)
            self.assertLess(
                actions.index("prepare-validation"), actions.index("mcp-ui-build")
            )
            self.assertLess(
                actions.index("mcp-ui-build"), actions.index("validation-acceptance")
            )
            self.assertNotIn("desktop-native", actions)
        for profile in ("fast", "mcp-cross", "native"):
            self.assertNotIn("prepare-validation", self.actions(profile))

    def test_linked_validation_profile_is_opt_in(self):
        for profile in ("linked-validation-cross", "linked-validation-win"):
            actions = self.actions(profile)
            self.assertLess(
                actions.index("prepare-linked-validation"),
                actions.index("mcp-ui-build"),
            )
            self.assertLess(
                actions.index("mcp-ui-build"),
                actions.index("linked-validation-acceptance"),
            )
            self.assertNotIn("prepare-validation", actions)
            self.assertNotIn("host", actions)
            self.assertNotIn("desktop-native", actions)
        for profile in (
            "fast",
            "mcp-cross",
            "validation-cross",
            "native",
        ):
            self.assertNotIn("prepare-linked-validation", self.actions(profile))

    def test_packaging_refuses_missing_late_or_paired_validation(self):
        for selected in (
            ["assistant-preview-linux", "package-assistant-preview"],
            [
                "prepare-linked-validation",
                "assistant-preview-linux",
                "package-assistant-preview",
                "linked-validation-acceptance",
            ],
            [
                "prepare-validation",
                "assistant-preview-linux",
                "validation-acceptance",
                "package-assistant-preview",
            ],
            [
                "prepare-validation",
                "prepare-linked-validation",
                "assistant-preview-linux",
                "linked-validation-acceptance",
                "package-assistant-preview",
            ],
        ):
            with self.subTest(selected=selected):
                config = copy.deepcopy(self.config)
                config["profiles"]["assistant-preview"]["actions"] = selected
                with (
                    patch("buildctl.plan.read_config", return_value=config),
                    self.assertRaises(ValueError),
                ):
                    load_config(Path("build.yml"))

    def test_validation_comparison_is_explicit_and_isolated(self):
        self.assertEqual(
            self.actions("validation-comparison"),
            [
                "validate",
                "prepare-runtime",
                "dependencies",
                "unit",
                "stub",
                "validation-comparison",
            ],
        )
        self.assertEqual(
            self.config["profiles"]["validation-comparison"]["platforms"], ["linux"]
        )
        for profile in self.config["profiles"]:
            if profile != "validation-comparison":
                self.assertNotIn("validation-comparison", self.actions(profile))

    def test_staging_host_observation_isolated(self):
        self.assertEqual(
            self.actions("staging-host-observe"),
            ["validate", "host", "staging-host-observe"],
        )
        for profile in ("fast", "ui", "runtime", "native", "preview", "qualify"):
            self.assertNotIn("staging-host-observe", self.actions(profile))

    def test_staging_host_adapter_isolated(self):
        self.assertEqual(
            self.actions("staging-host-adapter"),
            [
                "validate",
                "prepare-runtime",
                "dependencies",
                "unit",
                "stub",
                "host",
                "staging-host-adapter",
            ],
        )
        for profile in (
            "fast",
            "ui",
            "runtime",
            "native",
            "preview",
            "qualify",
            "staging-host-observe",
        ):
            self.assertNotIn("staging-host-adapter", self.actions(profile))

    def test_wasm_cad_isolated(self):
        self.assertEqual(
            self.actions("wasm-cad-lock"),
            ["validate", "prepare-runtime", "wasm-cad-lock"],
        )
        self.assertEqual(
            self.actions("wasm-cad")[-2:], ["prepare-forge", "wasm-cad-test"]
        )
        self.assertIn("staging-host-adapter", self.actions("wasm-cad"))
        for profile in ("fast", "ui", "runtime", "native", "preview", "qualify"):
            self.assertNotIn("wasm-cad-lock", self.actions(profile))
            self.assertNotIn("wasm-cad-test", self.actions(profile))
        self.assertNotIn("wasm-cad-lock", self.actions("wasm-cad"))

    def test_dag_errors(self):
        with self.assertRaises(ValueError):
            resolve({"a": {"needs": ["a"]}}, ["a"])
        with self.assertRaises(ValueError):
            resolve({"a": {"needs": ["missing"]}}, ["a"])

    def test_dependencies_once(self):
        self.assertEqual(len(self.actions("full")), len(set(self.actions("full"))))
        self.assertLess(
            self.actions("full").index("stub"), self.actions("full").index("runtime")
        )
        self.assertLess(
            self.actions("full").index("desktop-native"),
            self.actions("full").index("desktop-e2e"),
        )
