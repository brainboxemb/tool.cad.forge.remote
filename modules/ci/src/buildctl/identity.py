"""Single immutable build identity shared by executable and portable manifest."""
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import tomllib


def create(root: Path, runtime: Path, config: dict) -> dict:
    revision = _revision(root)
    runtime_revision = _revision(runtime)
    if runtime_revision != config["shared_runtime"]["revision"]:
        raise ValueError("Build identity runtime checkout differs from configured pin")
    source = json.loads((runtime / "runtime/sources.json").read_text(encoding="utf-8"))["forge"]
    step = source["step"]
    if not re.fullmatch(r"step[0-9]{4}", step):
        raise ValueError("Invalid Forge step")
    forge_revision = source["commit"]
    if not re.fullmatch(r"[0-9a-f]{40}", forge_revision):
        raise ValueError("Invalid Forge revision")
    app_version = _version(root)
    machine = platform.machine().lower()
    arch = {"amd64": "x64", "x86_64": "x64", "aarch64": "arm64"}.get(machine, machine)
    system = {"Linux": "linux", "Windows": "windows", "Darwin": "macos"}[platform.system()]
    run_id = os.environ.get("GITHUB_RUN_ID")
    attempt = os.environ.get("GITHUB_RUN_ATTEMPT")
    timestamp = datetime.now(timezone.utc)
    unique = f"run{run_id}-{attempt}" if run_id and attempt else timestamp.strftime("%Y%m%dT%H%M%SZ")
    archive_id = f"forge-cad-remote-{app_version}-dev-{step}-{revision[:12]}-{system}-{arch}-{unique}"
    return {
        "version": app_version,
        "development_version": app_version + "-dev",
        "remote_commit": revision,
        "built_at_utc": timestamp.isoformat(timespec="seconds"),
        "platform": system,
        "architecture": arch,
        "archive_id": archive_id,
        "github_run_id": run_id,
        "github_run_attempt": attempt,
        "forge": {"repository": source["repo"], "step": step, "revision": forge_revision,
                  "package_version": source.get("package_version")},
        "runtime": {"repository": config["shared_runtime"]["repository"],
                    "revision": runtime_revision, "version": _version(runtime)},
        "solidcraft_target": config["toolchain"]["solidcraft"],
    }


def _revision(root: Path) -> str:
    value = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    if not re.fullmatch(r"[0-9a-f]{40}", value):
        raise ValueError("Expected full checkout commit")
    return value


def _version(root: Path) -> str:
    return tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
