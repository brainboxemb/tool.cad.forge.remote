"""CI policy and build selection are separate and runner setup follows actions."""
from pathlib import Path
import tempfile
import tomllib
import unittest
import yaml

from buildctl.configuration import read_config
from buildctl.ci_support import runner_plan, write_outputs


class StructureTests(unittest.TestCase):
    def test_native_editor_enables_os_clipboard(self):
        manifest = tomllib.loads(Path("Cargo.toml").read_text(encoding="utf-8"))
        self.assertIn("clipboard", manifest["dependencies"]["eframe"]["features"])
        lock = tomllib.loads(Path("Cargo.lock").read_text(encoding="utf-8"))
        packages = {p["name"]: p for p in lock["package"]}
        self.assertIn("smithay-clipboard", packages["egui-winit"]["dependencies"])
        self.assertEqual(packages["smithay-clipboard"]["version"], "0.7.2")

    def test_linux_build_uses_portal_not_gtk_development_headers(self):
        manifest = tomllib.loads(Path("Cargo.toml").read_text(encoding="utf-8"))
        rfd = manifest["dependencies"]["rfd"]
        self.assertTrue(rfd.get("default-features", True))
        self.assertNotIn("gtk3", rfd.get("features", []))
        lock = tomllib.loads(Path("Cargo.lock").read_text(encoding="utf-8"))
        packages = {p["name"]: p for p in lock["package"]}
        self.assertFalse({"gtk-sys", "glib-sys", "gobject-sys", "libdbus-sys"} & packages.keys())
        self.assertIn("wayland-client", packages["rfd"]["dependencies"])
        config = read_config(Path("build.yml"))
        groups = config["runner"]["linux_packages"]
        compile_packages = {p for group in groups if "mcp-ui-build" in group["actions"] for p in group["packages"]}
        gui_packages = {p for group in groups if "mcp-ui-test" in group["actions"] for p in group["packages"]}
        self.assertFalse({"libgtk-3-dev", "libdbus-1-dev"} & compile_packages)
        self.assertTrue({"libgtk-3-0t64", "libdbus-1-3", "mesa-vulkan-drivers"} <= gui_packages)

    def test_build_only_selects_profile(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "ci.yml").write_text("schema: 1\ndefault_profile: fast\nprofiles: {fast: {}, full: {}}\n")
            path = root / "build.yml"
            path.write_text("schema: 1\nprofile: full\n")
            self.assertEqual(read_config(path)["selected_profile"], "full")
            self.assertEqual(read_config(path)["default_profile"], "fast")
            path.write_text("schema: 1\nprofile: full\nactions: {}\n")
            with self.assertRaises(ValueError):
                read_config(path)

    def test_runner_plan_selects_only_relevant_resources(self):
        config = read_config(Path("build.yml"))
        base = {"profile":"plan","actions":["validate"],"matrix":[],
                "secondary_profile":"","cache_lane":"plan"}
        plan = runner_plan(Path("."), config, base)
        self.assertFalse(plan["rust_enabled"])
        self.assertEqual(plan["cache_paths"], [])
        self.assertEqual(plan["artifact_paths"], [])
        self.assertIn("build/", plan["evidence_paths"])
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "outputs"
            write_outputs(output, plan)
            self.assertIn("matrix=[]", output.read_text())
            self.assertIn("rust_enabled=false", output.read_text())

    def test_parallel_jobs_and_aggregate_gate(self):
        workflow = yaml.safe_load(Path(".github/workflows/ci.yml").read_text(encoding="utf-8"))
        triggers = workflow.get("on", workflow.get(True))
        self.assertEqual(triggers["pull_request"]["types"], ["opened", "synchronize", "reopened"])
        self.assertEqual(triggers["push"]["branches"], ["dev"])
        jobs = workflow["jobs"]
        self.assertEqual(jobs["verify"]["needs"], "plan")
        self.assertEqual(jobs["qualify"]["needs"], "plan")
        self.assertEqual(set(jobs["result"]["needs"]), {"plan", "verify", "qualify"})
        self.assertEqual(jobs["result"]["name"], "ci")
        self.assertEqual(jobs["result"]["if"], "always()")
        self.assertEqual(jobs["qualify"]["strategy"]["fail-fast"], False)

    def test_cache_paths_and_workspaces_are_action_scoped(self):
        config = read_config(Path("build.yml"))
        base = {"profile":"plan","actions":["validate"],"matrix":[],
                "secondary_profile":"","cache_lane":"plan"}
        plan = runner_plan(Path("."), config, base)
        self.assertEqual(plan["rust_workspaces"], [". -> target"])
        self.assertEqual(plan["cache_paths"], [])
        self.assertIn(config["extended_profile"], config["profiles"])
