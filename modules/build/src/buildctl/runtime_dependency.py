"""Fetch the immutable shared runtime checkout and validate consumer dependency pins."""

import hashlib
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from collections.abc import Callable
from pathlib import Path

import yaml


def checkout(root: Path, spec: dict) -> Path:
    """Fetch the exact immutable Runtime revision into a clean dependency checkout."""
    revision = spec["revision"]
    repository = spec["repository"]
    if not re.fullmatch(r"[0-9a-f]{40}", revision):
        raise ValueError("Shared runtime requires a full immutable commit")
    if repository != "brainboxemb/lib.rs.cad.forge.runtime":
        raise ValueError("Unexpected shared runtime repository")
    destination = root / ".deps/forge-runtime"
    destination.parent.mkdir(exist_ok=True)
    if destination.exists():
        if _git(destination, "rev-parse", "HEAD") == revision and not _git(
            destination, "status", "--porcelain", "--untracked-files=normal"
        ):
            return destination
        raise ValueError(
            "Runtime checkout differs from the pin; remove .deps/forge-runtime explicitly"
        )
    with tempfile.TemporaryDirectory(
        dir=destination.parent, prefix="runtime-"
    ) as directory:
        work = Path(directory) / "checkout"
        work.mkdir()
        _git(work, "init", "--quiet")
        _git(work, "remote", "add", "origin", f"https://github.com/{repository}.git")
        _git(work, "fetch", "--depth=1", "--no-tags", "origin", revision)
        _git(work, "checkout", "--detach", "--quiet", "FETCH_HEAD")
        if _git(work, "rev-parse", "HEAD") != revision:
            raise ValueError("Shared runtime revision mismatch")
        work.rename(destination)
    return destination


def prepare_sources(root: Path, runtime: Path, command: Callable[..., None]) -> None:
    """Prepare frozen Forge sources through the pinned Runtime controller and verified cache."""
    # Cache only the verified blob store outside the checkout: actions/cache runs before Git checkout.
    cache = root / ".cache/shared-runtime"
    local = runtime / ".cache/python-sources"
    if cache.is_dir():
        shutil.copytree(cache, local, dirs_exist_ok=True)
    try:
        command(
            "shared-runtime-sources",
            sys.executable,
            runtime / "modules/ci/run.py",
            "--profile",
            "fast",
            "--action",
            "prepare-forge",
        )
    finally:
        if local.is_dir():
            shutil.copytree(local, cache, dirs_exist_ok=True)
    evidence = runtime / "build/sources.json"
    if not evidence.is_file():
        raise ValueError("Missing shared runtime source evidence")
    shutil.copyfile(evidence, root / "build/shared-runtime-sources.json")


def check_lock(root: Path, runtime: Path) -> str:
    """Check the consumer lock against qualified Runtime dependency identities."""
    policy = yaml.safe_load((runtime / "ci.yml").read_text(encoding="utf-8"))
    lock = root / "Cargo.lock"
    packages = tomllib.loads(lock.read_text(encoding="utf-8"))["package"]
    for name, pin in policy["lock"]["pins"].items():
        versions = {p["version"] for p in packages if p["name"] == name}
        if versions != {pin}:
            raise ValueError(f"{name}: expected {pin}, got {versions}")
    for name in ("rustpython-vm", "rustpython-stdlib"):
        matches = [p for p in packages if p["name"] == name]
        commit = policy["toolchain"].get("rustpython_commit")
        if len(matches) != 1 or (
            commit and not matches[0].get("source", "").endswith("#" + commit)
        ):
            raise ValueError(f"Consumer does not resolve the shared runtime's {name}")
    matches = [p for p in packages if p["name"] == "forge-runtime"]
    if len(matches) != 1 or "source" in matches[0]:
        raise ValueError("Expected exactly one local pinned forge-runtime dependency")
    hosts = [p for p in packages if p["name"] == "forge-wasmtime-probe"]
    revision = _git(runtime, "rev-parse", "HEAD")
    expected = f"git+https://github.com/brainboxemb/lib.rs.cad.forge.runtime.git?rev={revision}#{revision}"
    if len(hosts) != 1 or hosts[0].get("source") != expected:
        raise ValueError("Expected exactly one pinned optional Git host dependency")
    if any(p["name"] == "rustpython" for p in packages):
        raise ValueError("Obsolete application-local RustPython integration")
    return hashlib.sha256(lock.read_bytes()).hexdigest()


def _git(directory: Path, *args: str) -> str:
    run = subprocess.run(
        ["git", "-C", str(directory), *args],
        check=False,
        capture_output=True,
        encoding="utf-8",
        timeout=180,
    )
    if run.returncode:
        raise RuntimeError(f"Git {args[0]} failed: {run.stderr[-2000:]}")
    return run.stdout.strip()
