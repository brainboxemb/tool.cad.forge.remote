"""Run identical local/CI actions with per-action timing and logs."""

import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

from . import (
    forge_reference,
    identity,
    preview,
    runtime_dependency,
    validation_package,
    wasm_cad,
)
from .checks import test_directories
from .ci_support import assistant_desktop
from .console import echo

ROOT = Path(__file__).resolve().parents[4]
SYSTEM = {"Linux": "linux", "Windows": "windows", "Darwin": "macos"}


class Build:
    """Execute a resolved build plan and retain action-level evidence."""

    def __init__(self, config: dict, profile: str, actions: list[str]) -> None:
        """Initialize build state and the action evidence directory."""
        self.config = config
        self.actions = actions
        self.runtime_path = ROOT / ".deps/forge-runtime"
        self.output = ROOT / "build"
        self.logs = self.output / "logs"
        self.logs.mkdir(parents=True, exist_ok=True)
        self.report = {
            "profile": profile,
            "platform": SYSTEM[platform.system()],
            "toolchain": config["toolchain"],
            "result": "failed",
            "actions": [],
            "commands": [],
        }
        self._current_action = "standalone"

    def run(self) -> int:
        """Execute the selected actions and record results."""
        try:
            for name in self.actions:
                self._current_action = name
                started = time.monotonic()
                entry = {"name": name, "result": "failed"}
                self.report["actions"].append(entry)
                print(f"\n=== {name} ===", flush=True)
                try:
                    getattr(self, name.replace("-", "_"))()
                    entry["result"] = "passed"
                finally:
                    entry["seconds"] = round(time.monotonic() - started, 3)
                    self._write_report()
            self.report["result"] = "passed"
            return 0
        except Exception as error:
            self.report["error"] = str(error)
            print(f"Build failed: {error}", flush=True)
            return 1
        finally:
            self._write_report()

    def validate(self) -> None:
        """Run repository configuration and source checks."""
        for directory in test_directories(ROOT):
            owner = directory.parent.name
            self._command(
                f"{owner}-python-tests",
                sys.executable,
                "-m",
                "unittest",
                "discover",
                "-s",
                directory,
                "-p",
                "test_*.py",
            )

        self.python_style()

    def python_style(self) -> None:
        """Check maintained tooling with the shared pinned Ruff configuration."""
        self._command("python-lint", sys.executable, "-m", "ruff", "check", "modules")
        self._command(
            "python-format",
            sys.executable,
            "-m",
            "ruff",
            "format",
            "--diff",
            "modules",
        )

    def dependency_licenses(self) -> None:
        """Generate the locked dependency license inventory."""
        self._command(
            "dependency-licenses", sys.executable, "-m", "buildctl.dependency_licenses"
        )

    def release_inventory(self) -> None:
        """Generate the release source and artifact inventory."""
        self._command(
            "release-inventory", sys.executable, "-m", "buildctl.release_inventory"
        )

    def prepare_runtime(self) -> None:
        """Resolve and prepare the pinned Runtime sources."""
        self.runtime_path = runtime_dependency.checkout(
            ROOT, self.config["shared_runtime"]
        )
        self.report["shared_runtime_revision"] = self.config["shared_runtime"][
            "revision"
        ]
        self.identity = identity.create(ROOT, self.runtime_path, self.config)
        self.report["forge_reference"] = forge_reference.verify(
            ROOT, self.runtime_path, self.identity["forge"]
        )
        self.report["build_identity"] = self.identity
        (self.output / "build-identity.json").write_text(
            json.dumps(self.identity, indent=2), encoding="utf-8"
        )

    def mcp_dependency_refresh(self) -> None:
        """Refresh the independently locked MCP dependency graph."""
        # Explicit one-time resolution; normal builds never use this action.
        import base64

        lock = ROOT / "Cargo.lock"
        self._command("mcp-resolve", "cargo", "metadata", "--format-version", "1")
        self._command(
            "mcp-resolve-locked",
            "cargo",
            "metadata",
            "--locked",
            "--format-version",
            "1",
        )
        runtime_dependency.check_lock(ROOT, self.runtime_path)
        shutil.copyfile(lock, self.output / "mcp-Cargo.lock")
        encoded = base64.b64encode(lock.read_bytes()).decode("ascii")
        print("MCP_PRODUCT_LOCK_BASE64_BEGIN")
        for start in range(0, len(encoded), 120):
            print(encoded[start : start + 120])
        print("MCP_PRODUCT_LOCK_BASE64_END")

    def mcp_ui_build(self) -> None:
        """Build the MCP-enabled desktop application."""
        features = self._mcp_features()
        self._cargo(
            "mcp-feature-unit",
            "test",
            "--no-default-features",
            "--features",
            features,
            "--lib",
        )
        self._cargo(
            "mcp-ui-unit",
            "test",
            "--no-default-features",
            "--features",
            features,
            "--bin",
            "forge-cad-remote",
        )
        self._cargo(
            "mcp-ui-build",
            "build",
            "--no-default-features",
            "--features",
            features,
            "--bin",
            "forge-cad-remote",
        )

    def mcp_windows_test(self) -> None:
        """Qualify the Windows MCP integration."""
        if platform.system() != "Windows":
            raise ValueError("Windows ACP gate requires Windows")
        env = dict(os.environ, FORGE_TEST_PYTHON=sys.executable)
        self._cargo(
            "mcp-windows-acp",
            "test",
            "--no-default-features",
            "--features",
            self._mcp_features(),
            "--lib",
            "windows_tests",
            "--",
            "--ignored",
            "--test-threads=1",
            "--nocapture",
            env=env,
        )
        self.assistant_native_windows_test()

    def assistant_native_windows_test(self) -> None:
        """Qualify native Assistant window behavior on Windows."""
        proof = self.output / "assistant-native-window-windows.json"
        proof.unlink(missing_ok=True)
        self._command(
            "assistant-native-window-windows",
            sys.executable,
            "-m",
            "remote_qualification.assistant_native_window_windows",
            self._executable("forge-cad-remote"),
        )
        evidence = json.loads(proof.read_text(encoding="utf-8"))
        if evidence.get("result") != "passed":
            raise ValueError("Windows native Assistant window gate not passed")

    def assistant_native_window_test(self) -> None:
        """Qualify native Assistant window behavior on Linux."""
        self._command(
            "assistant-native-window",
            "xvfb-run",
            "-a",
            "-s",
            "-screen 0 1280x900x24",
            sys.executable,
            "-m",
            "remote_qualification.assistant_native_window",
            self._executable("forge-cad-remote"),
            env=dict(os.environ, WINIT_UNIX_BACKEND="x11"),
        )

    def mcp_ui_test(self) -> None:
        """Qualify the desktop MCP interaction."""
        self._gui("ui-regression", self._executable("forge-cad-remote"))
        self.assistant_native_window_test()
        self._command(
            "incoming-mcp-ui",
            "xvfb-run",
            "-a",
            "-s",
            "-screen 0 1280x900x24",
            sys.executable,
            "-m",
            "remote_qualification.incoming_mcp_ui",
            self._executable("forge-cad-remote"),
            env=dict(os.environ, WINIT_UNIX_BACKEND="x11"),
        )

    def dependencies(self) -> None:
        """Restore and verify the locked build dependencies."""
        lock = ROOT / "Cargo.lock"
        if not lock.exists():
            raise ValueError(
                "Missing committed Cargo.lock; dependency changes require explicit lock maintenance"
            )
        self.report["cargo_lock_sha256"] = runtime_dependency.check_lock(
            ROOT, self.runtime_path
        )
        shutil.copyfile(lock, self.output / "Cargo.lock")

    def unit(self) -> None:
        """Run the ordinary Rust unit tests."""
        self._cargo("core-unit", "test", "--no-default-features", "--lib")

    def stub(self) -> None:
        """Run the deterministic MCP stub tests."""
        env = dict(os.environ, FORGE_TEST_PYTHON=sys.executable)
        self._cargo(
            "stub-stdio",
            "test",
            "--no-default-features",
            "--lib",
            "mcp::tests",
            "--",
            "--ignored",
            env=env,
        )

    def prepare_forge(self) -> None:
        """Prepare the pinned Forge reference inputs."""
        runtime_dependency.prepare_sources(ROOT, self.runtime_path, self._command)

    def prepare_validation(self) -> None:
        """Build the paired validation worker."""
        self.validation_identity = validation_package.build(
            ROOT, self.runtime_path, self.identity, self._command
        )
        self.report["validation_identity"] = self.validation_identity

    def prepare_linked_validation(self) -> None:
        """Build the linked validation worker."""
        self.validation_identity, self.validation_guest = (
            validation_package.build_guest(
                ROOT, self.runtime_path, self.identity, self._command
            )
        )
        self.report["validation_identity"] = self.validation_identity

    def linked_validation_acceptance(self) -> None:
        """Exercise acceptance of the linked validation worker."""
        self.report["linked_validation_acceptance"] = validation_package.qualify_linked(
            ROOT, self._executable("forge-cad-remote"), self.identity
        )

    def validation_acceptance(self) -> None:
        """Exercise acceptance of the paired validation worker."""
        self.report["validation_acceptance"] = validation_package.qualify(
            ROOT, self._executable("forge-cad-remote"), self.identity
        )

    def validation_comparison(self) -> None:
        """Compare paired and linked validation behavior."""
        from . import validation_comparison

        def build_adapter(adapter, expected, guest, directory):
            self.validation_identity = expected
            self.validation_guest = guest if adapter == "linked" else None
            features = (
                "incoming-mcp,linked-validation"
                if adapter == "linked"
                else "incoming-mcp"
            )
            self._cargo(
                f"comparison-{adapter}-build",
                "build",
                "--no-default-features",
                "--features",
                features,
                "--bin",
                "forge-cad-remote",
            )
            binary = directory / self._executable("forge-cad-remote").name
            shutil.copy2(self._executable("forge-cad-remote"), binary)
            return binary

        try:
            self.report["validation_comparison"] = validation_comparison.compare(
                ROOT, self.runtime_path, self.identity, self._command, build_adapter
            )
        finally:
            self.validation_guest = None
            self.validation_identity = None

    def runtime(self) -> None:
        """Run Runtime integration tests."""
        # A combined desktop qualification uses the desktop feature graph once.
        # Standalone runtime/native profiles remain free of GUI dependencies.
        if "desktop-build" in self.actions:
            self._cargo("runtime-unit", "test", *self._assistant_features(), "--lib")
        else:
            self._cargo(
                "runtime-unit",
                "test",
                "--no-default-features",
                "--features",
                "native-runtime",
                "--lib",
            )

    def worker_build(self) -> None:
        """Build the native worker executable."""
        self._cargo(
            "worker-build",
            "build",
            "--no-default-features",
            "--features",
            "native-runtime",
            "--example",
            "native_worker",
        )

    def host(self) -> None:
        """Build the host executable."""
        self._command("host-download", sys.executable, "-m", "buildctl.solidcraft_host")

    def staging_host_observe(self) -> None:
        """Verify the staged host observation interface."""
        self._command(
            "staging-host-observe",
            sys.executable,
            "-m",
            "remote_qualification.staging_host_probe",
        )

    def staging_host_adapter(self) -> None:
        """Verify the staged host adapter."""
        system = platform.system()
        if system not in {"Linux", "Windows"}:
            raise ValueError("Private staging adapter gate requires Linux or Windows")
        root = ROOT / ".host" / self.config["toolchain"]["solidcraft"]
        executable = "solidcraft-cli.exe" if system == "Windows" else "solidcraft-cli"
        candidates = [p for p in root.rglob(executable) if p.is_file()]
        if len(candidates) != 1:
            raise ValueError("Expected one checksum-qualified SolidCraft CLI")
        env = dict(os.environ, FORGE_TEST_SOLIDCRAFT_CLI=str(candidates[0].resolve()))
        features = ("--features", "wasm-staging") if system == "Windows" else ()
        if system == "Windows":
            self._cargo(
                "staging-windows-check",
                "check",
                "--no-default-features",
                *features,
                "--lib",
                env=env,
            )
            self._cargo(
                "staging-windows-unit",
                "test",
                "--no-default-features",
                *features,
                "--lib",
                env=env,
            )
            self._cargo(
                "staging-windows-contained",
                "test",
                "--no-default-features",
                *features,
                "--lib",
                "windows_job_tree_and_pipes",
                "--",
                "--ignored",
                "--test-threads=1",
                "--nocapture",
                env=env,
            )
        self._cargo(
            "staging-host-adapter",
            "test",
            "--no-default-features",
            *features,
            "--lib",
            "process_transport::solidcraft_stage::actual_host",
            "--",
            "--ignored",
            "--test-threads=1",
            "--nocapture",
            env=env,
        )

    def wasm_cad_lock(self) -> None:
        """Check the isolated WASM CAD dependency graph."""
        # Explicit maintenance profile; normal gates always consume the committed lock.
        action = (
            "refresh-lock" if (ROOT / "tests/wasm-cad/Cargo.lock").exists() else "lock"
        )
        self._command(
            "wasm-cad-lock", sys.executable, "-m", "buildctl.wasm_cad", action
        )

    def wasm_cad_test(self) -> None:
        """Run the WASM CAD qualification."""
        system = platform.system()
        if system not in {"Linux", "Windows"}:
            raise ValueError("Experimental WASM CAD gate requires Linux or Windows")
        root = ROOT / ".host" / self.config["toolchain"]["solidcraft"]
        executable = "solidcraft-cli.exe" if system == "Windows" else "solidcraft-cli"
        candidates = [p for p in root.rglob(executable) if p.is_file()]
        if len(candidates) != 1:
            raise ValueError("Expected one checksum-qualified SolidCraft CLI")
        editor = []
        if getattr(self, "wasm_identity", None):
            binary = self._executable("forge-cad-remote")
            if wasm_cad.digest(binary) != self.report.get("artifact_sha256"):
                raise ValueError("Integrated editor differs from desktop build")
            editor = [str(binary.resolve())]
        else:
            self._prepare_wasm_guests()
        self._command(
            "wasm-cad",
            sys.executable,
            "-m",
            "buildctl.wasm_cad",
            "test",
            str(candidates[0].resolve()),
            *editor,
        )
        if editor and wasm_cad.digest(binary) != self.report["artifact_sha256"]:
            raise ValueError("WASM gate changed integrated executable")

    def prepare_wasm_preview(self) -> None:
        """Prepare the pinned guest once before building the integrated desktop."""
        if not getattr(self, "validation_identity", None):
            raise ValueError("Integrated preview requires paired validation first")
        with validation_package.cached_runtime(ROOT, self.runtime_path, self.identity):
            self._prepare_wasm_guests()
        guest, identity, build = wasm_cad.execution_identity()
        if build != self.identity:
            raise ValueError("Execution guest differs from prepared build")
        self.wasm_guest = guest.resolve()
        self.wasm_identity = identity
        self.report["wasm_identity"] = identity

    def wasm_cad_windows_editor_test(self) -> None:
        """Require actual Windows desktop publication by the integrated executable."""
        if platform.system() != "Windows" or not getattr(self, "wasm_identity", None):
            raise ValueError(
                "Windows editor gate requires the integrated Windows build"
            )
        self.wasm_cad_test()

    def wasm_cad_private_test(self) -> None:
        """Qualify the Windows private gate without declaring a GUI gate."""
        if platform.system() != "Windows":
            raise ValueError("Windows private WASM CAD requires Windows")
        self.wasm_cad_test()

    def native_test(self) -> None:
        """Qualify the native CAD worker."""
        self._native_test(self._executable("examples/native_worker"))

    def ui_build(self) -> None:
        """Build the desktop UI."""
        self._cargo(
            "ui-unit",
            "test",
            "--no-default-features",
            "--features",
            "desktop",
            "--bin",
            "forge-cad-remote",
        )
        self._cargo(
            "ui-build",
            "build",
            "--no-default-features",
            "--features",
            "desktop",
            "--bin",
            "forge-cad-remote",
        )

    def ui_test(self) -> None:
        """Exercise the desktop UI."""
        self._gui("ui-test", self._executable("forge-cad-remote"))

    def desktop_build(self) -> None:
        """Build the integrated desktop application."""
        self._cargo(
            "desktop-unit",
            "test",
            *self._assistant_features(),
            "--bin",
            "forge-cad-remote",
        )
        self._cargo(
            "desktop-build",
            "build",
            *self._assistant_features(),
            "--bin",
            "forge-cad-remote",
        )
        self.report["artifact_sha256"] = hashlib.sha256(
            self._executable("forge-cad-remote").read_bytes()
        ).hexdigest()

    def project_ui_preflight(self) -> None:
        """Fail early on actual Windows project controls, without CAD."""
        if platform.system() != "Windows" or not getattr(self, "wasm_identity", None):
            raise ValueError("Project preflight requires integrated Windows build")
        binary = self._executable("forge-cad-remote")
        expected = self.report["artifact_sha256"]
        if wasm_cad.digest(binary) != expected:
            raise ValueError("Project preflight binary differs from desktop build")
        output = self.output / "project-ui-preflight"
        (output / "result.json").unlink(missing_ok=True)
        self._command(
            "project-ui-preflight",
            sys.executable,
            "-m",
            "remote_qualification.project_ui_preflight",
            binary.resolve(),
            output.resolve(),
        )
        proof = json.loads((output / "result.json").read_text(encoding="utf-8"))
        if (
            proof.get("result") != "passed"
            or proof.get("binary_sha256") != expected
            or proof.get("build_identity") != self.identity
            or proof.get("no_cad") is not True
            or proof.get("settings_loaded") is not True
            or proof.get("explorer_loaded") is not True
            or wasm_cad.digest(binary) != expected
        ):
            raise ValueError("Incomplete exact project UI preflight evidence")

    def desktop_native(self) -> None:
        """Qualify native desktop CAD behavior."""
        self._native_test(self._executable("forge-cad-remote"))

    def desktop_e2e(self) -> None:
        """Run the end-to-end desktop qualification."""
        self._gui(
            "desktop-e2e", self._executable("forge-cad-remote"), "--solidcraft", ".host"
        )

    def assistant_preview_linux(self) -> None:
        """Qualify Assistant preview behavior on Linux."""
        if platform.system() != "Linux":
            raise ValueError("Linux Assistant preview requires Linux")
        proof = self.output / "incoming-mcp-ui.json"
        proof.unlink(missing_ok=True)
        self.assistant_native_window_test()
        self._command(
            "assistant-preview-ui",
            "xvfb-run",
            "-a",
            "-s",
            "-screen 0 1280x900x24",
            sys.executable,
            "-m",
            "remote_qualification.incoming_mcp_ui",
            self._executable("forge-cad-remote"),
            env=dict(os.environ, WINIT_UNIX_BACKEND="x11"),
        )
        evidence = json.loads(proof.read_text(encoding="utf-8"))
        if evidence.get("result") != "passed":
            raise ValueError("Assistant GUI suite not passed")
        self._assistant_evidence("linux-gui", evidence.get("cases", []))

    def assistant_preview_windows(self) -> None:
        """Qualify Assistant preview behavior on Windows."""
        if platform.system() != "Windows":
            raise ValueError("Windows Assistant preview requires Windows")
        env = dict(os.environ, FORGE_TEST_PYTHON=sys.executable)
        self._cargo(
            "assistant-preview-windows",
            "test",
            *self._assistant_features(),
            "--lib",
            "windows_tests",
            "--",
            "--ignored",
            "--test-threads=1",
            "--nocapture",
            env=env,
        )
        log = (self.logs / "assistant-preview-windows.log").read_text(encoding="utf-8")
        cases = []
        for case in ("normal", "leader-exits", "blocked", "oversize"):
            if f"Windows ACP Job Object verified: {case}" in log:
                cases.append("job-" + case)
        if (
            "Windows ACP chat verified: actual subprocess, model choice, two turns, stream, cancel and cleanup"
            in log
        ):
            cases.append("chat")
        if (
            "Windows ACP npm adapter verified: discovered Node executable and absolute script argument"
            in log
        ):
            cases.append("npm-node")
        self.assistant_native_windows_test()
        self._assistant_evidence("windows-process", cases)

    def package_assistant_preview(self) -> None:
        """Package the qualified Assistant preview."""
        self.report["preview"] = preview.package(
            ROOT,
            self._executable("forge-cad-remote"),
            self.config,
            assistant=True,
            wasm="prepare-wasm-preview" in self.actions,
        )

    def package_preview(self) -> None:
        """Package the qualified desktop preview."""
        manifest = preview.package(
            ROOT, self._executable("forge-cad-remote"), self.config
        )
        self.report["preview"] = manifest

    def _prepare_wasm_guests(self) -> None:
        # Separate timed/logged actions: the shared guest build may be expensive
        # on a cold runner, and must not consume the consumer's build deadline.
        env = dict(os.environ, BUILD_EXTENDED="0", BUILD_TARGET="", BUILD_PROFILE="")
        self._command(
            "wasm-cad-shared-guest",
            sys.executable,
            self.runtime_path / "modules/ci/run.py",
            "--profile",
            "wasmtime-staged-python",
            "--action",
            "wasmtime-staged-python-build",
            env=env,
        )
        self._command(
            "wasm-cad-shared-source",
            sys.executable,
            self.runtime_path / "modules/ci/run.py",
            "--profile",
            "wasmtime-staged-source",
            "--action",
            "wasmtime-staged-source-build",
            env=env,
        )

    def _mcp_features(self):
        return (
            "incoming-mcp,linked-validation"
            if "prepare-linked-validation" in self.actions
            else "incoming-mcp"
        )

    def _assistant_features(self):
        if "prepare-wasm-preview" in self.actions:
            return ("--features", "incoming-mcp,wasm-run-preview")
        return ("--features", "incoming-mcp") if assistant_desktop(self.actions) else ()

    def _assistant_evidence(self, gate, cases):
        binary = self._executable("forge-cad-remote")
        digest = hashlib.sha256(binary.read_bytes()).hexdigest()
        if digest != self.report.get("artifact_sha256"):
            raise ValueError(
                "Assistant qualification binary differs from desktop build"
            )
        proof = {
            "result": "passed",
            "gate": gate,
            "cases": sorted(cases),
            "binary_sha256": digest,
            "build_identity": self.identity,
        }
        (self.output / "assistant-preview-evidence.json").write_text(
            json.dumps(proof, indent=2), encoding="utf-8"
        )

    def _native_test(self, exe):
        jobs = self.config["runner"]["native_workers"][SYSTEM[platform.system()]]
        self._command(
            "native-geometry",
            sys.executable,
            "-m",
            "remote_qualification.native_worker",
            exe,
            ".host",
            "--jobs",
            str(jobs),
        )

    def _gui(self, name, exe, *args):
        if platform.system() != "Linux":
            raise ValueError("GUI gate is currently defined for Linux only")
        command = [
            sys.executable,
            "-m",
            "remote_qualification.native_control",
            exe,
            *args,
        ]
        if not os.environ.get("DISPLAY"):
            command = ["xvfb-run", "-a", "-s", "-screen 0 1280x900x24", *command]
        self._command(name, *command, env=dict(os.environ, WINIT_UNIX_BACKEND="x11"))

    def _cargo(self, name, action, *args, env=None):
        env = dict(os.environ if env is None else env)
        env.setdefault("FORGE_TEST_PYTHON", sys.executable)
        env.pop("FORGE_REMOTE_VALIDATION_IDENTITY", None)
        env.pop("FORGE_REMOTE_VALIDATION_GUEST", None)
        if getattr(self, "validation_guest", None):
            env["FORGE_REMOTE_VALIDATION_GUEST"] = str(self.validation_guest)
        if getattr(self, "validation_identity", None):
            env["FORGE_REMOTE_VALIDATION_IDENTITY"] = json.dumps(
                self.validation_identity, separators=(",", ":")
            )
        env.pop("FORGE_REMOTE_STAGED_GUEST", None)
        env.pop("FORGE_REMOTE_STAGED_IDENTITY", None)
        if getattr(self, "wasm_identity", None):
            env["FORGE_REMOTE_STAGED_GUEST"] = str(self.wasm_guest)
            env["FORGE_REMOTE_STAGED_IDENTITY"] = json.dumps(self.wasm_identity)
        env["FORGE_REMOTE_BUILD_REVISION"] = self.identity["remote_commit"][:12]
        env["FORGE_REMOTE_BUILD_IDENTITY"] = json.dumps(
            self.identity, separators=(",", ":"), ensure_ascii=True
        )
        self._command(name, "cargo", action, "--locked", *args, env=env)

    def _executable(self, name):
        return ROOT / "target/debug" / (name + (".exe" if os.name == "nt" else ""))

    def _write_report(self):
        (self.output / "report.json").write_text(
            json.dumps(self.report, indent=2), encoding="utf-8"
        )

    def _command(self, label, *args, env=None):
        """Measure each subprocess separately, including failures and timeouts."""
        entry = {"name": label, "action": self._current_action, "result": "failed"}
        self.report["commands"].append(entry)
        started = time.monotonic()
        try:
            self._execute_command(label, *args, env=env)
            entry["result"] = "passed"
        finally:
            entry["seconds"] = round(time.monotonic() - started, 3)

    def _execute_command(self, label, *args, env=None):
        command = [str(arg) for arg in args]
        env = dict(os.environ if env is None else env)
        env["PYTHONIOENCODING"] = "utf-8"
        source_paths = [
            str(ROOT / "modules" / owner / "src")
            for owner in ("ci", "build", "release", "verification")
        ]
        env["PYTHONPATH"] = os.pathsep.join(
            source_paths + ([env["PYTHONPATH"]] if env.get("PYTHONPATH") else [])
        )
        print("+", command, flush=True)
        log_path = self.logs / f"{label}.log"
        with log_path.open("w", encoding="utf-8") as log:
            process = subprocess.Popen(
                command,
                cwd=ROOT,
                env=env,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                encoding="utf-8",
                errors="replace",
            )

            def drain():
                for line in process.stdout:
                    log.write(line)
                    log.flush()
                    echo(line)

            reader = threading.Thread(target=drain, daemon=True)
            reader.start()
            try:
                status = process.wait(timeout=1800)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
                raise
            finally:
                reader.join(timeout=10)
            if status:
                raise RuntimeError(f"{label} exited with {status}; see {log_path}")
