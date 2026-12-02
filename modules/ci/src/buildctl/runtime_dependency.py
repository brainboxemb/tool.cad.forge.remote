"""Fetch the immutable shared runtime checkout and validate consumer dependency pins."""
import base64
import hashlib
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib

import yaml


def checkout(root: Path, spec: dict) -> Path:
    revision = spec["revision"]
    repository = spec["repository"]
    if not re.fullmatch(r"[0-9a-f]{40}", revision):
        raise ValueError("Shared runtime requires a full immutable commit")
    if repository != "brainboxemb/lib.rs.cad.forge.runtime":
        raise ValueError("Unexpected shared runtime repository")
    destination = root / ".deps/forge-runtime"
    destination.parent.mkdir(exist_ok=True)
    if destination.exists():
        if (_git(destination, "rev-parse", "HEAD") == revision
                and not _git(destination, "status", "--porcelain", "--untracked-files=normal")):
            return destination
        raise ValueError("Runtime checkout differs from the pin; remove .deps/forge-runtime explicitly")
    with tempfile.TemporaryDirectory(dir=destination.parent, prefix="runtime-") as directory:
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


def prepare_sources(root: Path, runtime: Path, command) -> None:
    # Cache only the verified blob store outside the checkout: actions/cache runs before Git checkout.
    cache = root / ".cache/shared-runtime"
    local = runtime / ".cache/python-sources"
    if cache.is_dir():
        shutil.copytree(cache, local, dirs_exist_ok=True)
    try:
        command("shared-runtime-sources", sys.executable, runtime / "modules/ci/run.py",
                "--profile", "fast", "--action", "prepare-forge")
    finally:
        if local.is_dir():
            shutil.copytree(local, cache, dirs_exist_ok=True)
    evidence = runtime / "build/sources.json"
    if not evidence.is_file():
        raise ValueError("Missing shared runtime source evidence")
    shutil.copyfile(evidence, root / "build/shared-runtime-sources.json")


def check_lock(root: Path, runtime: Path) -> str:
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
        if len(matches) != 1 or (commit and not matches[0].get("source", "").endswith("#" + commit)):
            raise ValueError(f"Consumer does not resolve the shared runtime's {name}")
    matches = [p for p in packages if p["name"] == "forge-runtime"]
    if len(matches) != 1 or "source" in matches[0]:
        raise ValueError("Expected exactly one local pinned forge-runtime dependency")
    if any(p["name"] == "rustpython" for p in packages):
        raise ValueError("Obsolete application-local RustPython integration")
    return hashlib.sha256(lock.read_bytes()).hexdigest()


def refresh_lock(root: Path, runtime: Path, command) -> None:
    """Explicit development-only maintenance; normal builds never update the lock."""
    # The replaced interpreter has an incompatible zlib pin; the old lock must not
    # constrain this explicitly authorized dependency refresh. Normal builds stay locked.
    lock = root / "Cargo.lock"
    lock.unlink(missing_ok=True)
    command("resolve-consumer-lock", "cargo", "generate-lockfile")
    policy = yaml.safe_load((runtime / "ci.yml").read_text(encoding="utf-8"))
    lock = root / "Cargo.lock"
    for name, pin in policy["lock"]["pins"].items():
        packages = tomllib.loads(lock.read_text(encoding="utf-8"))["package"]
        versions = {p["version"] for p in packages if p["name"] == name}
        for version in sorted(versions - {pin}):
            command("align-" + name, "cargo", "update", "-p", f"{name}@{version}", "--precise", pin)
    check_lock(root, runtime)
    encoded = base64.b64encode(lock.read_bytes()).decode("ascii")
    for start in range(0, len(encoded), 1500):
        print("LOCK_CHUNK:" + encoded[start:start + 1500], flush=True)


def _git(directory: Path, *args: str) -> str:
    run = subprocess.run(["git", "-C", str(directory), *args], check=False,
                         capture_output=True, encoding="utf-8", timeout=180)
    if run.returncode:
        raise RuntimeError(f"Git {args[0]} failed: {run.stderr[-2000:]}")
    return run.stdout.strip()
