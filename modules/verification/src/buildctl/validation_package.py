"""Build the validation worker from the exact pinned runtime and verify the actual pair."""

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path

from . import unified_guest
from .validation_resources import run_self_test

NAME = "forge-validation-worker" + (".exe" if os.name == "nt" else "")
CASES = {
    "private-denied",
    "syntax-error",
    "guessed-api",
    "valid-model",
    "stale-denied",
    "no-cad-run",
    "project-valid",
    "project-unsaved-helper",
    "project-missing-import",
    "project-recovery-isolated",
}
LOCKS = ("Cargo.lock",)


def digest(path: Path) -> str:
    """Hash an immutable file using SHA-256."""
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def verify_worker(
    root: Path, manifest: dict, identity: dict, lock_hashes: list[str] | None = None
) -> dict:
    """Verify the worker manifest and exact executable against the expected identity."""
    if (
        manifest.get("schema") != 2
        or manifest.get("result") != "passed"
        or manifest.get("executable") != NAME
    ):
        raise ValueError("Unqualified validation worker package")
    expected = verify_identity(manifest, identity)
    hashes = manifest.get("lock_sha256")
    if (
        not isinstance(hashes, list)
        or len(hashes) != len(LOCKS)
        or any(not re.fullmatch(r"[0-9a-f]{64}", str(value)) for value in hashes)
        or (lock_hashes is not None and hashes != lock_hashes)
    ):
        raise ValueError("Worker lock identity mismatch")
    binary = root / NAME
    if not binary.is_file() or digest(binary) != manifest.get("executable_sha256"):
        raise ValueError("Worker executable checksum mismatch")
    return expected


def verify_identity(manifest: dict, identity: dict) -> dict:
    """Require the manifest to identify the exact pinned guest and Runtime."""
    expected = manifest.get("identity", {})
    if (
        not isinstance(expected, dict)
        or set(expected)
        != {"runtime_revision", "forge_step", "forge_revision", "guest_sha256"}
        or expected["runtime_revision"] != identity["runtime"]["revision"]
        or expected["forge_step"] != identity["forge"]["step"]
        or expected["forge_revision"] != identity["forge"]["revision"]
        or not re.fullmatch(r"[0-9a-f]{64}", str(expected["guest_sha256"]))
    ):
        raise ValueError("Worker Forge/runtime identity mismatch")
    return expected


@contextmanager
def cached_runtime(root: Path, runtime: Path, identity: dict) -> Iterator[None]:
    """Retain dependency build caches without accepting cached test evidence."""
    # The pinned runtime's own controller owns compilation and actual acceptance.
    # Cache Cargo targets and content-addressed source blobs, never qualification reports.
    cache = root / ".cache/validation-worker-targets" / identity["runtime"]["revision"]
    cache.mkdir(parents=True, exist_ok=True)
    local = runtime / ".cache"
    local.mkdir(exist_ok=True)
    # The consolidated Runtime uses its standard Cargo target directory.
    target = runtime / "target"
    cached_target = cache / "target"
    source_cache = cache / "python-sources"
    source_local = local / "python-sources"
    if source_cache.is_dir():
        shutil.copytree(source_cache, source_local, dirs_exist_ok=True)
    try:
        if cached_target.is_dir() and not target.exists():
            cached_target.rename(target)
        yield
    finally:
        if source_local.is_dir():
            shutil.copytree(source_local, source_cache, dirs_exist_ok=True)
        if target.is_dir():
            if cached_target.exists():
                shutil.rmtree(cached_target)
            target.rename(cached_target)


def build(
    root: Path, runtime: Path, identity: dict, command: Callable[..., None]
) -> dict:
    """Build and verify a fresh paired validation worker using the pinned Runtime."""
    # Never restore cached qualification reports or a worker executable as proof.
    package = runtime / "build/validation-worker"
    if package.exists():
        shutil.rmtree(package)
    locks = [digest(runtime / name) for name in LOCKS]
    with cached_runtime(root, runtime, identity):
        env = dict(os.environ, BUILD_EXTENDED="0", BUILD_TARGET="", BUILD_PROFILE="")
        command(
            "shared-runtime-validation-worker",
            sys.executable,
            runtime / "modules/ci/run.py",
            "--profile",
            "validation-worker-platform",
            "--action",
            "validation-worker-build",
            env=env,
        )
        manifest = json.loads((package / "manifest.json").read_text(encoding="utf-8"))
        worker_identity = verify_worker(package, manifest, identity, locks)
        if locks != [digest(runtime / name) for name in LOCKS]:
            raise ValueError("Validation build modified pinned locks")
        destination = root / "target/debug"
        destination.mkdir(parents=True, exist_ok=True)
        shutil.copy2(package / NAME, destination / NAME)
        verify_worker(destination, manifest, identity, locks)
        output = root / "build/validation-worker.json"
        output.write_text(json.dumps(manifest, indent=2), encoding="utf-8")
        return worker_identity


def build_guest(
    root: Path, runtime: Path, identity: dict, command: Callable[..., None]
) -> tuple[dict, Path]:
    """Build the exact shared guest and verify its lock and identity."""
    # Prepare the exact shared guest once; do not build a native worker.
    manifest_path = runtime / "build/validation-guest.json"
    manifest_path.unlink(missing_ok=True)
    locks = [digest(runtime / name) for name in LOCKS]
    verify_linked_lock(root, runtime, identity["runtime"]["revision"])
    with cached_runtime(root, runtime, identity):
        env = dict(os.environ, BUILD_EXTENDED="0", BUILD_TARGET="", BUILD_PROFILE="")
        command(
            "shared-runtime-validation-guest",
            sys.executable,
            runtime / "modules/ci/run.py",
            "--profile",
            "validation-guest",
            "--action",
            "validation-guest-build",
            env=env,
        )
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        guest, expected = verify_guest(runtime / "build", manifest, identity, locks)
        if locks != [digest(runtime / name) for name in LOCKS]:
            raise ValueError("Guest build changed pinned locks")
        (root / "build/validation-guest.json").write_text(
            json.dumps(manifest, indent=2), encoding="utf-8"
        )
        return expected, guest.resolve()


def build_unified_guest(
    root: Path, runtime: Path, identity: dict, command: Callable[..., None]
) -> tuple[dict, Path]:
    """Build and qualify the one shared guest from the immutable Runtime."""
    manifest_path = runtime / "build/unified-guest.json"
    manifest_path.unlink(missing_ok=True)
    locks = [digest(runtime / name) for name in LOCKS]
    verify_linked_lock(root, runtime, identity["runtime"]["revision"])
    with cached_runtime(root, runtime, identity):
        env = dict(os.environ, BUILD_EXTENDED="0", BUILD_TARGET="", BUILD_PROFILE="")
        command(
            "shared-runtime-unified-guest",
            sys.executable,
            runtime / "modules/ci/run.py",
            "--profile",
            "unified-runtime-platform",
            "--action",
            "unified-runtime-build",
            env=env,
        )
        guest, _, manifest = unified_guest.identity(runtime, identity)
        if locks != [digest(runtime / name) for name in LOCKS]:
            raise ValueError("Unified guest build changed pinned locks")
        (root / "build/validation-guest.json").write_text(
            json.dumps(manifest, indent=2), encoding="utf-8"
        )
        return manifest["identity"], guest.resolve()


def verify_guest(
    root: Path, manifest: dict, identity: dict, locks: list[str]
) -> tuple[Path, dict]:
    """Verify the guest manifest, lock hashes, identity and guest bytes."""
    if (
        set(manifest) != {"schema", "guest", "identity", "lock_sha256"}
        or manifest["schema"] != 2
        or manifest["guest"] not in {"forge_project_input.wasm", "forge_unified.wasm"}
        or manifest["lock_sha256"] != locks
    ):
        raise ValueError("Unexpected validation guest manifest")
    if manifest["guest"] == "forge_unified.wasm":
        guest, _, projected = unified_guest.identity(root.parent, identity)
        if projected != manifest:
            raise ValueError("Unified validation manifest differs from execution")
        return guest, projected["identity"]
    expected = verify_identity(manifest, identity)
    guest = root / manifest["guest"]
    if not guest.is_file() or digest(guest) != expected["guest_sha256"]:
        raise ValueError("Validation guest checksum mismatch")
    return guest, expected


def verify_linked_lock(root: Path, runtime: Path, revision: str) -> None:
    """Require the ordinary Git host identity and all qualified host dependencies."""

    def rows(path):
        return tomllib.loads(path.read_text(encoding="utf-8"))["package"]

    def identities(packages):
        return {
            (p["name"], p["version"], p.get("source"), p.get("checksum"))
            for p in packages
            if "source" in p
        }

    product = rows(root / "Cargo.lock")
    qualification = rows(root / "tests/wasm-cad/Cargo.lock")
    host_name = "forge-wasmtime-probe"
    url = "https://github.com/brainboxemb/lib.rs.cad.forge.runtime.git"
    expected_source = f"git+{url}?rev={revision}#{revision}"
    for packages in (product, qualification):
        hosts = [p for p in packages if p["name"] == host_name]
        if len(hosts) != 1 or hosts[0].get("source") != expected_source:
            raise ValueError(
                "Host dependency does not match the pinned Runtime Git revision"
            )
    # The actual staged host regression lock is the host graph baseline.
    # Its extra consumer dependencies are already part of the Remote lock.
    missing = identities(qualification) - identities(product)
    if missing:
        raise ValueError(f"Linked host lock identities changed: {sorted(missing)}")
    upstream = rows(runtime / "Cargo.lock")
    if len([p for p in upstream if p["name"] == host_name and "source" not in p]) != 1:
        raise ValueError("Missing consolidated Runtime host member")


def qualify_linked(root: Path, binary: Path, identity: dict) -> dict:
    """Qualify the linked validation application without a sibling worker."""
    manifest = json.loads(
        (root / "build/validation-guest.json").read_text(encoding="utf-8")
    )
    runtime = root / ".deps/forge-runtime"
    _, expected = verify_guest(
        runtime / "build",
        manifest,
        identity,
        [digest(runtime / name) for name in LOCKS],
    )
    # Copy only the actual linked binary into a new private directory. No
    # installed sibling executable, guest file, or system Python is supplied.
    with tempfile.TemporaryDirectory() as directory:
        isolated = Path(directory) / binary.name
        shutil.copy2(binary, isolated)
        if (isolated.parent / NAME).exists() or digest(isolated) != digest(binary):
            raise ValueError("Unexpected sibling or changed linked binary")
        if embedded_identity(isolated) != expected:
            raise ValueError("Linked validation guest identity mismatch")
        proof, elapsed, resources = run_self_test(isolated, cwd=directory)
        if (
            proof.get("result") != "passed"
            or proof.get("identity") != expected
            or set(proof.get("cases", [])) != CASES
        ):
            raise ValueError("Incomplete linked validation acceptance")
        if sorted(p.name for p in Path(directory).iterdir()) != [binary.name]:
            raise ValueError("Linked validation created unexpected files")
    proof.update(
        binary_sha256=digest(binary),
        build_identity=identity,
        no_sibling=True,
        binary_bytes=binary.stat().st_size,
        self_test_seconds=elapsed,
        resource_observation=resources,
    )
    (root / "build/linked-validation-acceptance.json").write_text(
        json.dumps(proof, indent=2), encoding="utf-8"
    )
    print(
        "VALIDATION_RESOURCES "
        + json.dumps(
            {
                "adapter": "linked",
                "identity": proof["identity"],
                "binary_bytes": proof["binary_bytes"],
                "worker_bytes": proof.get("worker_bytes"),
                "self_test_seconds": proof["self_test_seconds"],
                "resource_observation": proof["resource_observation"],
            },
            sort_keys=True,
        ),
        flush=True,
    )
    return proof


def verify_linked(root: Path, binary: Path, identity: dict) -> tuple[dict, dict]:
    """Require fresh guest bytes and exact no-sibling acceptance for packaging."""
    manifest = json.loads(
        (root / "build/validation-guest.json").read_text(encoding="utf-8")
    )
    runtime = root / ".deps/forge-runtime"
    _, expected = verify_guest(
        runtime / "build",
        manifest,
        identity,
        [digest(runtime / name) for name in LOCKS],
    )
    proof = json.loads(
        (root / "build/linked-validation-acceptance.json").read_text(encoding="utf-8")
    )
    if (
        proof.get("result") != "passed"
        or proof.get("identity") != expected
        or set(proof.get("cases", [])) != CASES
        or len(proof["cases"]) != len(CASES)
        or proof.get("build_identity") != identity
        or proof.get("binary_sha256") != digest(binary)
        or proof.get("binary_bytes") != binary.stat().st_size
        or proof.get("no_sibling") is not True
        or "worker_sha256" in proof
        or "worker_bytes" in proof
        or embedded_identity(binary) != expected
    ):
        raise ValueError("Missing or mismatched linked validation acceptance")
    return manifest, proof


def embedded_identity(binary: Path) -> dict:
    """Read the validation identity embedded in the application."""
    return json.loads(
        subprocess.check_output(
            [str(binary.resolve()), "--validation-identity-json"],
            encoding="utf-8",
            timeout=15,
        )
    )


def qualify(
    root: Path, binary: Path, identity: dict, *, cwd: Path | None = None
) -> dict:
    """Qualify the application and its paired worker using actual acceptance."""
    manifest = json.loads(
        (root / "build/validation-worker.json").read_text(encoding="utf-8")
    )
    worker_identity = verify_worker(binary.parent, manifest, identity)
    if embedded_identity(binary) != worker_identity:
        raise ValueError("Remote binary does not embed the qualified worker identity")
    # Use the actual compiled Remote binary, actual supervised worker and model
    # grant. No separate fake adapter or alternate source evaluation route.
    proof, elapsed, resources = run_self_test(binary.resolve(), cwd=cwd)
    proof["self_test_seconds"] = elapsed
    proof["resource_observation"] = resources
    if (
        proof.get("result") != "passed"
        or proof.get("identity") != worker_identity
        or set(proof.get("cases", [])) != CASES
    ):
        raise ValueError("Incomplete paired validation acceptance")
    proof["binary_sha256"] = digest(binary)
    proof["worker_sha256"] = manifest["executable_sha256"]
    proof["binary_bytes"] = binary.stat().st_size
    proof["worker_bytes"] = (binary.parent / NAME).stat().st_size
    proof["build_identity"] = identity
    (root / "build/validation-acceptance.json").write_text(
        json.dumps(proof, indent=2), encoding="utf-8"
    )
    print(
        "VALIDATION_RESOURCES "
        + json.dumps(
            {
                "adapter": "paired",
                "identity": proof["identity"],
                "binary_bytes": proof["binary_bytes"],
                "worker_bytes": proof.get("worker_bytes"),
                "self_test_seconds": proof["self_test_seconds"],
                "resource_observation": proof["resource_observation"],
            },
            sort_keys=True,
        ),
        flush=True,
    )
    return proof


def verify_pair(root: Path, binary: Path, identity: dict) -> tuple[dict, dict]:
    """Verify the exact paired application and worker acceptance evidence."""
    manifest = json.loads(
        (root / "build/validation-worker.json").read_text(encoding="utf-8")
    )
    expected = verify_worker(binary.parent, manifest, identity)
    proof = json.loads(
        (root / "build/validation-acceptance.json").read_text(encoding="utf-8")
    )
    if (
        proof.get("result") != "passed"
        or proof.get("identity") != expected
        or set(proof.get("cases", [])) != CASES
        or proof.get("build_identity") != identity
        or proof.get("binary_sha256") != digest(binary)
        or proof.get("worker_sha256") != manifest["executable_sha256"]
    ):
        raise ValueError("Missing or mismatched paired validation acceptance")
    if embedded_identity(binary) != expected:
        raise ValueError("Packaged Remote validation identity mismatch")
    return manifest, proof
