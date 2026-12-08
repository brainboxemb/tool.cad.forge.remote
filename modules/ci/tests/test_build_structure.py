"""CI policy and build selection are separate and runner setup follows actions."""

import ast
import tempfile
import tomllib
import unittest
from pathlib import Path

import yaml
from buildctl.ci_support import runner_plan, rust_cache_lane, write_outputs
from buildctl.configuration import read_config
from buildctl.plan import resolve


class StructureTests(unittest.TestCase):
    def test_actual_mcp_listener_retains_original_sdk_contract(self):
        manifest = tomllib.loads(Path("Cargo.toml").read_text(encoding="utf-8"))
        self.assertEqual(
            manifest["workspace"]["dependencies"]["rmcp"]["version"], "=3.12.1"
        )
        ui = Path(
            "modules/verification/src/remote_qualification/incoming_mcp_ui.py"
        ).read_text(encoding="utf-8")
        calls = {
            ast.dump(node)
            for node in ast.walk(ast.parse(ui))
            if isinstance(node, ast.Call)
        }
        for expression in (
            'modern(first, "server/discover")',
            "tools(first)",
            'call(first, "app_info")',
            "http(first, init)",
            "qualify_http_parser(first, case)",
        ):
            self.assertIn(ast.dump(ast.parse(expression, mode="eval").body), calls)
        for marker in (
            "notifications/initialized",
            "legacy-protocol",
            "missing-auth",
            "wrong-auth",
            "origin",
            "host",
            "forwarded",
            "oversize",
            "malformed",
            "unknown-tool",
        ):
            self.assertIn(marker, ui)

    def test_root_cargo_workspace_has_one_release_identity(self):
        manifest = tomllib.loads(Path("Cargo.toml").read_text(encoding="utf-8"))
        workspace = manifest["workspace"]
        self.assertEqual(workspace["resolver"], "3")
        self.assertEqual(workspace["members"], [])
        self.assertEqual(workspace["default-members"], ["."])
        self.assertEqual(
            set(workspace["exclude"]),
            {
                ".deps/forge-runtime",
                "tests/wasm-cad",
            },
        )
        for key in ("version", "license", "edition", "rust-version", "publish"):
            self.assertEqual(manifest["package"][key], {"workspace": True})
        common = workspace["package"]
        self.assertEqual(common["license"], "MIT")
        self.assertFalse(common["publish"])
        lock = tomllib.loads(Path("Cargo.lock").read_text(encoding="utf-8"))
        matches = [
            p for p in lock["package"] if p["name"] == manifest["package"]["name"]
        ]
        self.assertEqual(len(matches), 1)
        self.assertEqual(matches[0]["version"], common["version"])
        direct = dict(manifest["dependencies"])
        for target in manifest["target"].values():
            direct.update(target["dependencies"])
        self.assertEqual(set(direct), set(workspace["dependencies"]))
        for name, spec in direct.items():
            self.assertTrue(spec["workspace"], name)
            self.assertNotIn("version", spec, name)
            value = workspace["dependencies"][name]
            if isinstance(value, dict):
                self.assertNotIn("optional", value, name)
        self.assertEqual(
            workspace["dependencies"]["forge-runtime"]["path"], ".deps/forge-runtime"
        )
        host = workspace["dependencies"]["forge-wasm-host"]
        self.assertEqual(host["package"], "forge-wasmtime-probe")
        self.assertEqual(
            host["git"], "https://github.com/brainboxemb/lib.rs.cad.forge.runtime.git"
        )
        config = read_config(Path("build.yml"))
        self.assertEqual(host["rev"], config["shared_runtime"]["revision"])
        self.assertEqual(
            manifest["features"]["linked-validation"],
            ["incoming-mcp", "dep:forge-wasm-host"],
        )
        self.assertNotIn("linked-validation", manifest["features"]["default"])

    def test_native_editor_enables_os_clipboard(self):
        manifest = tomllib.loads(Path("Cargo.toml").read_text(encoding="utf-8"))
        self.assertIn(
            "clipboard", manifest["workspace"]["dependencies"]["eframe"]["features"]
        )
        lock = tomllib.loads(Path("Cargo.lock").read_text(encoding="utf-8"))
        packages = {p["name"]: p for p in lock["package"]}
        self.assertIn("smithay-clipboard", packages["egui-winit"]["dependencies"])
        self.assertEqual(packages["smithay-clipboard"]["version"], "0.7.2")

    def test_linux_build_uses_portal_not_gtk_development_headers(self):
        manifest = tomllib.loads(Path("Cargo.toml").read_text(encoding="utf-8"))
        rfd = manifest["workspace"]["dependencies"]["rfd"]
        self.assertTrue(rfd.get("default-features", True))
        self.assertNotIn("gtk3", rfd.get("features", []))
        lock = tomllib.loads(Path("Cargo.lock").read_text(encoding="utf-8"))
        packages = {p["name"]: p for p in lock["package"]}
        self.assertFalse(
            {"gtk-sys", "glib-sys", "gobject-sys", "libdbus-sys"} & packages.keys()
        )
        self.assertIn("wayland-client", packages["rfd"]["dependencies"])
        config = read_config(Path("build.yml"))
        groups = config["runner"]["linux_packages"]
        compile_packages = {
            p
            for group in groups
            if "mcp-ui-build" in group["actions"]
            for p in group["packages"]
        }
        gui_packages = {
            p
            for group in groups
            if "mcp-ui-test" in group["actions"]
            for p in group["packages"]
        }
        self.assertFalse({"libgtk-3-dev", "libdbus-1-dev"} & compile_packages)
        self.assertTrue(
            {"libgtk-3-0t64", "libdbus-1-3", "mesa-vulkan-drivers"} <= gui_packages
        )

    def test_actual_wasm_publication_has_desktop_runtime_libraries(self):
        config = read_config(Path("build.yml"))
        packages = {
            p
            for group in config["runner"]["linux_packages"]
            if "wasm-cad-test" in group["actions"]
            for p in group["packages"]
        }
        self.assertTrue(
            {"libxkbcommon-x11-dev", "xvfb", "mesa-vulkan-drivers"} <= packages
        )

    def test_build_only_selects_profile(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "ci.yml").write_text(
                "schema: 1\ndefault_profile: fast\nprofiles: {fast: {}, full: {}}\n"
            )
            path = root / "build.yml"
            path.write_text("schema: 1\nprofile: full\n")
            self.assertEqual(read_config(path)["selected_profile"], "full")
            self.assertEqual(read_config(path)["default_profile"], "fast")
            path.write_text("schema: 1\nprofile: full\nactions: {}\n")
            with self.assertRaises(ValueError):
                read_config(path)

    def test_runner_plan_selects_only_relevant_resources(self):
        config = read_config(Path("build.yml"))
        base = {
            "profile": "plan",
            "actions": ["validate"],
            "matrix": [],
            "secondary_profile": "",
            "cache_lane": "plan",
        }
        plan = runner_plan(Path("."), config, base)
        self.assertFalse(plan["rust_enabled"])
        self.assertEqual(plan["cache_paths"], [])
        self.assertEqual(plan["shared_input_paths"], [])
        self.assertEqual(plan["shared_input_key"], "")
        self.assertEqual(plan["artifact_paths"], [])
        self.assertIn("build/", plan["evidence_paths"])
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "outputs"
            write_outputs(output, plan)
            self.assertIn("matrix=[]", output.read_text())
            self.assertIn("rust_enabled=false", output.read_text())

    def test_parallel_jobs_and_aggregate_gate(self):
        workflow = yaml.safe_load(
            Path(".github/workflows/ci.yml").read_text(encoding="utf-8")
        )
        triggers = workflow.get("on", workflow.get(True))
        self.assertEqual(
            triggers["pull_request"]["types"], ["opened", "synchronize", "reopened"]
        )
        self.assertEqual(triggers["push"]["branches"], ["dev"])
        jobs = workflow["jobs"]
        self.assertEqual(jobs["plan"]["steps"][0]["with"]["fetch-depth"], 2)
        step = next(s for s in jobs["plan"]["steps"] if s.get("id") == "plan")
        self.assertEqual(
            step["env"]["BUILD_DIFF_BASE"],
            "${{ github.event.pull_request.base.sha || github.event.before || '' }}",
        )
        self.assertEqual(jobs["verify"]["needs"], "plan")
        self.assertEqual(jobs["qualify"]["needs"], "plan")
        self.assertEqual(set(jobs["result"]["needs"]), {"plan", "verify", "qualify"})
        self.assertEqual(jobs["result"]["name"], "ci")
        self.assertEqual(jobs["result"]["if"], "always()")
        self.assertEqual(jobs["qualify"]["strategy"]["fail-fast"], False)
        self.assertEqual(jobs["verify"]["timeout-minutes"], 40)
        self.assertEqual(
            jobs["qualify"]["timeout-minutes"],
            "${{ matrix.os == 'windows-latest' && needs.plan.outputs.secondary_profile == 'integrated-preview-win' && 60 || 40 }}",
        )
        self.assertEqual(
            workflow["concurrency"],
            {
                "group": "ci-${{ github.event_name == 'pull_request' && github.ref || github.run_id }}",
                "cancel-in-progress": True,
            },
        )
        self.assertEqual(
            jobs["verify"]["concurrency"],
            {
                "group": "ci-verify-${{ github.event_name == 'push' && github.ref || github.run_id }}-${{ needs.plan.outputs.profile == 'plan' && 'narrative' || 'build' }}",
                "cancel-in-progress": True,
            },
        )
        self.assertEqual(
            jobs["qualify"]["concurrency"],
            {
                "group": "ci-qualify-${{ github.event_name == 'push' && github.ref || github.run_id }}-${{ matrix.os }}",
                "cancel-in-progress": True,
            },
        )

    def test_standard_rust_cache_keeps_only_successful_dependencies(self):
        action = yaml.safe_load(
            Path(".github/actions/build/action.yml").read_text(encoding="utf-8")
        )
        step = next(
            s
            for s in action["runs"]["steps"]
            if s.get("uses", "").startswith("Swatinem/rust-cache@")
        )
        settings = step["with"]
        self.assertEqual(settings["cache-workspace-crates"], "false")
        self.assertEqual(settings["cache-bin"], "false")
        self.assertEqual(settings["cache-on-failure"], "false")
        self.assertEqual(
            settings["shared-key"],
            "${{ steps.plan.outputs.rust_cache_lane || steps.plan.outputs.cache_lane }}",
        )
        self.assertEqual(
            settings["workspaces"], "${{ steps.plan.outputs.rust_workspaces }}"
        )

    def test_cache_paths_and_workspaces_are_action_scoped(self):
        config = read_config(Path("build.yml"))
        base = {
            "profile": "plan",
            "actions": ["validate"],
            "matrix": [],
            "secondary_profile": "",
            "cache_lane": "plan",
        }
        plan = runner_plan(Path("."), config, base)
        self.assertEqual(plan["rust_workspaces"], [". -> target"])
        self.assertEqual(plan["cache_paths"], [])
        self.assertIn(config["extended_profile"], config["profiles"])

    def test_shared_input_cache_exact_identity_independent_of_lane(self):
        config = read_config(Path("build.yml"))
        config["runner"]["shared_input_cache"] = {
            "name": "worker-test-v1",
            "actions": ["prepare-validation-test"],
            "paths": [".cache/test-worker"],
            "identity": ["toolchain.rust"],
        }
        base = {
            "profile": "test",
            "actions": ["prepare-validation-test"],
            "matrix": [],
            "secondary_profile": "",
            "cache_lane": "ui",
        }
        a = runner_plan(Path("."), config, base)
        b = runner_plan(Path("."), config, {**base, "cache_lane": "full"})
        self.assertEqual(a["shared_input_paths"], [".cache/test-worker"])
        self.assertEqual(a["shared_input_key"], b["shared_input_key"])
        self.assertEqual(len(a["shared_input_key"]), 64)
        self.assertNotIn(".cache/test-worker", a["cache_paths"])
        config["toolchain"]["rust"] = "different-version"
        c = runner_plan(Path("."), config, base)
        self.assertNotEqual(a["shared_input_key"], c["shared_input_key"])
        no_action = runner_plan(Path("."), config, {**base, "actions": ["validate"]})
        self.assertEqual(no_action["shared_input_key"], "")
        self.assertEqual(no_action["shared_input_paths"], [])
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "outputs"
            write_outputs(output, a)
            self.assertIn(
                "shared_input_key=" + a["shared_input_key"], output.read_text()
            )
            self.assertIn(
                "shared_input_paths<<END_PATHS\n.cache/test-worker", output.read_text()
            )
        config["runner"]["input_caches"].append(
            {"actions": ["prepare-validation-test"], "paths": [".cache/test-worker"]}
        )
        with self.assertRaisesRegex(ValueError, "overlap"):
            runner_plan(Path("."), config, base)

    def test_portable_assistant_profiles_require_linked_validation(self):
        config = read_config(Path("build.yml"))
        for profile in (
            "assistant-preview",
            "assistant-preview-win",
            "integrated-preview",
            "integrated-preview-win",
        ):
            with self.subTest(profile=profile):
                order = resolve(
                    config["actions"], config["profiles"][profile]["actions"]
                )
                self.assertIn("prepare-linked-validation", order)
                self.assertIn("linked-validation-acceptance", order)
                self.assertNotIn("prepare-validation", order)
                self.assertNotIn("validation-acceptance", order)
                self.assertLess(
                    order.index("stub"), order.index("prepare-linked-validation")
                )
                self.assertLess(
                    order.index("linked-validation-acceptance"),
                    order.index("package-assistant-preview"),
                )
                if profile.startswith("integrated"):
                    self.assertLess(
                        order.index("prepare-linked-validation"),
                        order.index("prepare-wasm-preview"),
                    )
                    self.assertIn(
                        "wasm-cad-windows-editor-test"
                        if profile.endswith("-win")
                        else "wasm-cad-test",
                        order,
                    )

    def test_rust_cache_lanes_follow_actual_cargo_feature_graph(self):
        config = read_config(Path("build.yml"))
        expected = {
            "fast": "core",
            "plan": "core",
            "release-inventory": "core",
            "dependency-licenses": "dependency-metadata",
            "dependency-licenses-platform": "dependency-metadata",
            "ui": "ui-desktop-v1",
            "mcp-ui": "ui-mcp-v1",
            "mcp-cross": "ui-mcp-v1",
            "mcp-win": "ui-mcp-v1",
            "validation-cross": "ui-mcp-v1",
            "validation-win": "ui-mcp-v1",
            "linked-validation-cross": "ui-mcp-linked-v1",
            "linked-validation-win": "ui-mcp-linked-v1",
            "runtime": "runtime",
            "native": "runtime",
            "consumer": "full-native-v1",
            "consumer-native": "full-native-v1",
            "full": "full-native-v1",
            "platform": "full-native-v1",
            "preview": "full-native-v1",
            "qualify": "full-native-v1",
            "assistant-preview": "full",
            "assistant-preview-win": "full",
            "integrated-preview": "full-wasm-v1",
            "integrated-preview-win": "full-wasm-v1",
        }
        for profile, lane in expected.items():
            actions = resolve(config["actions"], config["profiles"][profile]["actions"])
            self.assertEqual(rust_cache_lane(actions), lane, profile)
            base = {
                "profile": profile,
                "actions": actions,
                "matrix": [],
                "secondary_profile": "",
                "cache_lane": "unchanged-input-lane",
            }
            plan = runner_plan(Path("."), config, base)
            self.assertEqual(plan["rust_cache_lane"], lane)
            self.assertEqual(plan["cache_lane"], "unchanged-input-lane")
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "outputs"
            write_outputs(output, plan)
            self.assertIn("rust_cache_lane=full", output.read_text())
        action = (Path(".github/actions/build/action.yml")).read_text(encoding="utf-8")
        self.assertIn(
            "shared-key: ${{ steps.plan.outputs.rust_cache_lane || steps.plan.outputs.cache_lane }}",
            action,
        )
        self.assertIn(
            "inputs-v2-${{ runner.os }}-${{ steps.plan.outputs.cache_lane }}-", action
        )

    def test_wasm_cad_harness_is_a_test_only_crate(self):
        config = read_config(Path("build.yml"))
        root = Path("tests/wasm-cad")
        manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
        self.assertFalse(manifest["package"]["publish"])
        self.assertEqual(manifest["dependencies"]["forge-cad-remote"]["path"], "../..")
        spec = manifest["dependencies"]["forge-wasmtime-probe"]
        self.assertEqual(
            spec["git"], "https://github.com/brainboxemb/lib.rs.cad.forge.runtime.git"
        )
        self.assertEqual(spec["rev"], config["shared_runtime"]["revision"])
        self.assertNotIn("path", spec)
        lock = tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))
        hosts = [p for p in lock["package"] if p["name"] == "forge-wasmtime-probe"]
        self.assertEqual(len(hosts), 1)
        self.assertEqual(
            hosts[0]["source"], f"git+{spec['git']}?rev={spec['rev']}#{spec['rev']}"
        )
        self.assertTrue((root / "Cargo.lock").is_file())
        self.assertFalse(Path("experiments").exists())
        actions = resolve(config["actions"], config["profiles"]["wasm-cad"]["actions"])
        base = {
            "profile": "wasm-cad",
            "actions": actions,
            "matrix": [],
            "secondary_profile": "",
            "cache_lane": "core",
        }
        self.assertIn(
            "tests/wasm-cad -> ../../.cache/wasm-cad-target",
            runner_plan(Path("."), config, base)["rust_workspaces"],
        )
        for profile in ("fast", "assistant-preview", "consumer"):
            actions = resolve(config["actions"], config["profiles"][profile]["actions"])
            self.assertNotIn("wasm-cad-test", actions)

    def test_validation_cache_same_exact_key_across_real_profiles(self):
        config = read_config(Path("build.yml"))
        base = {
            "profile": "validation-cross",
            "actions": ["prepare-validation"],
            "matrix": [],
            "secondary_profile": "",
            "cache_lane": "ui",
        }
        ui = runner_plan(Path("."), config, base)
        full = runner_plan(
            Path("."),
            config,
            {
                **base,
                "profile": "assistant-preview",
                "cache_lane": "full",
                "actions": ["prepare-validation", "prepare-forge", "host"],
            },
        )
        self.assertEqual(ui["shared_input_key"], full["shared_input_key"])
        self.assertEqual(ui["shared_input_paths"], [".cache/validation-worker-targets"])
        self.assertEqual(full["shared_input_paths"], ui["shared_input_paths"])
        self.assertNotIn(".cache/validation-worker-targets", full["cache_paths"])
        config["shared_runtime"]["revision"] = "0" * 40
        changed = runner_plan(Path("."), config, base)
        self.assertNotEqual(changed["shared_input_key"], ui["shared_input_key"])

    def test_unified_runtime_cache_covers_actual_private_and_integrated_profiles(self):
        config = read_config(Path("build.yml"))

        def selected(profile):
            spec = config["profiles"][profile]
            return runner_plan(
                Path("."),
                config,
                {
                    "profile": profile,
                    "actions": resolve(config["actions"], spec["actions"]),
                    "matrix": [],
                    "secondary_profile": "",
                    "cache_lane": "test",
                },
            )

        profiles = (
            "integrated-preview",
            "integrated-preview-win",
            "wasm-cad",
            "wasm-cad-cross",
            "wasm-cad-private",
        )
        unified = selected(profiles[0])["shared_input_key"]
        self.assertTrue(unified)
        for profile in profiles:
            with self.subTest(profile=profile):
                plan = selected(profile)
                self.assertEqual(plan["shared_input_key"], unified)
                self.assertEqual(
                    plan["shared_input_paths"], [".cache/validation-worker-targets"]
                )
                self.assertNotIn(
                    ".cache/validation-worker-targets", plan["cache_paths"]
                )
        legacy = selected("assistant-preview")["shared_input_key"]
        self.assertTrue(legacy)
        self.assertNotEqual(legacy, unified)
        self.assertEqual(selected("fast")["shared_input_key"], "")
        # Legacy cache key is unchanged by the optional ABI4 discriminator.
        group = config["runner"]["shared_input_cache"]
        actions = group.pop("unified_actions")
        self.assertEqual(selected("assistant-preview")["shared_input_key"], legacy)
        self.assertEqual(selected("wasm-cad-private")["shared_input_key"], "")
        group["unified_actions"] = actions
        config["shared_runtime"]["revision"] = "0" * 40
        self.assertNotEqual(selected("wasm-cad-private")["shared_input_key"], unified)
