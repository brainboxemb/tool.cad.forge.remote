"""Run identical local/CI actions with per-action timing and logs."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import threading
import time

from buildctl.plan import load_config, resolve, select

ROOT = Path(__file__).resolve().parents[1]
SYSTEM = {"Linux": "linux", "Windows": "windows", "Darwin": "macos"}


class Build:
    def __init__(self, config, profile, actions):
        self.actions = actions
        self.output = ROOT / "build"
        self.logs = self.output / "logs"
        self.logs.mkdir(parents=True, exist_ok=True)
        self.report = {"profile": profile, "platform": SYSTEM[platform.system()],
                       "toolchain": config["toolchain"], "result": "failed", "actions": []}

    def run(self):
        try:
            for name in self.actions:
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

    def validate(self):
        self._command("build-plan-tests", sys.executable, "-m", "unittest", "discover",
                      "-s", "tests", "-p", "test_build_*.py")

    def dependencies(self):
        lock = ROOT / "Cargo.lock"
        if not lock.exists():
            raise ValueError("Missing committed Cargo.lock; dependency changes require explicit lock maintenance")
        self._command("cargo-lock-check", sys.executable, "scripts/prepare_cargo.py", "--check")
        shutil.copyfile(lock, self.output / "Cargo.lock")
        self.report["cargo_lock_sha256"] = hashlib.sha256(lock.read_bytes()).hexdigest()

    def unit(self):
        self._cargo("core-unit", "test", "--no-default-features", "--lib")

    def stub(self):
        env = dict(os.environ, FORGE_TEST_PYTHON=sys.executable)
        self._cargo("stub-stdio", "test", "--no-default-features", "--lib",
                    "mcp::tests", "--", "--ignored", env=env)

    def prepare_forge(self):
        self._command("forge-source-inventory", sys.executable, "scripts/prepare_forge.py")

    def runtime(self):
        self._cargo("runtime-unit", "test", "--no-default-features", "--features", "native-runtime", "--lib")

    def worker_build(self):
        self._cargo("worker-build", "build", "--no-default-features", "--features", "native-runtime", "--example", "native_worker")

    def host(self):
        self._command("host-download", sys.executable, "tests/solidcraft_host.py")

    def native_test(self):
        self._native_test(self._executable("examples/native_worker"))

    def ui_build(self):
        self._cargo("ui-unit", "test", "--no-default-features", "--features", "desktop", "--bin", "forge-cad-remote")
        self._cargo("ui-build", "build", "--no-default-features", "--features", "desktop", "--bin", "forge-cad-remote")

    def ui_test(self):
        self._gui("ui-test", self._executable("forge-cad-remote"))

    def desktop_build(self):
        self._cargo("desktop-unit", "test", "--bin", "forge-cad-remote")
        self._cargo("desktop-build", "build", "--bin", "forge-cad-remote")
        self.report["artifact_sha256"] = hashlib.sha256(self._executable("forge-cad-remote").read_bytes()).hexdigest()

    def desktop_native(self):
        self._native_test(self._executable("forge-cad-remote"))

    def desktop_e2e(self):
        self._gui("desktop-e2e", self._executable("forge-cad-remote"), "--solidcraft", ".host")

    def _native_test(self, exe):
        self._command("native-geometry", sys.executable, "tests/native_worker.py", exe, ".host")

    def _gui(self, name, exe, *args):
        if platform.system() != "Linux":
            raise ValueError("GUI gate is currently defined for Linux only")
        command = [sys.executable, "tests/native_control.py", exe, *args]
        if not os.environ.get("DISPLAY"):
            command = ["xvfb-run", "-a", "-s", "-screen 0 1280x900x24", *command]
        self._command(name, *command, env=dict(os.environ, WINIT_UNIX_BACKEND="x11"))

    def _cargo(self, name, action, *args, env=None):
        self._command(name, "cargo", action, "--locked", *args, env=env)

    def _executable(self, name):
        return ROOT / "target/debug" / (name + (".exe" if os.name == "nt" else ""))

    def _write_report(self):
        (self.output / "report.json").write_text(json.dumps(self.report, indent=2), encoding="utf-8")

    def _command(self, label, *args, env=None):
        command = [str(arg) for arg in args]
        env = dict(os.environ if env is None else env)
        env["PYTHONPATH"] = str(ROOT) + (os.pathsep + env["PYTHONPATH"] if env.get("PYTHONPATH") else "")
        print("+", command, flush=True)
        log_path = self.logs / f"{label}.log"
        with log_path.open("w", encoding="utf-8") as log:
            process = subprocess.Popen(command, cwd=ROOT, env=env, stdout=subprocess.PIPE,
                                       stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
            def drain():
                for line in process.stdout:
                    log.write(line)
                    log.flush()
                    print(line, end="", flush=True)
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


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--profile")
    parser.add_argument("--action", action="append")
    parser.add_argument("--pr-title", default="")
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--github-output", type=Path)
    args = parser.parse_args()
    config = load_config(ROOT / "build.yml")
    profile = select(config, args.profile, args.pr_title)
    spec = config["profiles"][profile]
    actions = resolve(config["actions"], args.action or spec["actions"])
    plan = {"profile":profile, "actions":actions, "platforms":spec["platforms"],
            "gui": any(a in actions for a in ("ui-test", "desktop-e2e")),
            "desktop": any(a in actions for a in ("ui-build", "desktop-build")),
            "runtime": "runtime" in actions}
    plan["cache_lane"] = ("full" if plan["runtime"] else "ui") if plan["desktop"] else ("runtime" if plan["runtime"] else "core")
    print(json.dumps(plan, indent=2), flush=True)
    if args.github_output:
        runners = {"windows":"windows-latest", "macos":"macos-latest"}
        matrix = [runners[p] for p in spec["platforms"][1:]]
        with args.github_output.open("a", encoding="utf-8") as output:
            for key, value in {"profile":profile,"matrix":json.dumps(matrix),
                               "secondary_profile":spec.get("secondary_profile", ""),
                               "gui":str(plan["gui"]).lower(), "desktop":str(plan["desktop"]).lower(),
                               "runtime":str(plan["runtime"]).lower(),
                               "rust":config["toolchain"]["rust"], "cache_lane":plan["cache_lane"]}.items():
                output.write(f"{key}={value}\n")
    if args.dry_run:
        return 0
    return Build(config, profile, actions).run()


if __name__ == "__main__":
    sys.exit(main())
