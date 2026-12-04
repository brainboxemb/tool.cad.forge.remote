"""Build the validation worker from the exact pinned runtime and verify the actual pair."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

NAME = "forge-validation-worker" + (".exe" if os.name == "nt" else "")
CASES = {"private-denied", "syntax-error", "guessed-api", "valid-model", "stale-denied", "no-cad-run"}
LOCKS = ("Cargo.lock",)


def digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def verify_worker(root: Path, manifest: dict, identity: dict, lock_hashes=None) -> dict:
    if (manifest.get("schema") != 2 or manifest.get("result") != "passed"
            or manifest.get("executable") != NAME):
        raise ValueError("Unqualified validation worker package")
    expected = manifest.get("identity", {})
    if (not isinstance(expected, dict) or set(expected) !=
            {"runtime_revision", "forge_step", "forge_revision", "guest_sha256"}
            or expected["runtime_revision"] != identity["runtime"]["revision"]
            or expected["forge_step"] != identity["forge"]["step"]
            or expected["forge_revision"] != identity["forge"]["revision"]
            or not re.fullmatch(r"[0-9a-f]{64}", str(expected["guest_sha256"]))):
        raise ValueError("Worker Forge/runtime identity mismatch")
    hashes = manifest.get("lock_sha256")
    if (not isinstance(hashes, list) or len(hashes) != len(LOCKS)
            or any(not re.fullmatch(r"[0-9a-f]{64}", str(value)) for value in hashes)
            or (lock_hashes is not None and hashes != lock_hashes)):
        raise ValueError("Worker lock identity mismatch")
    binary = root / NAME
    if not binary.is_file() or digest(binary) != manifest.get("executable_sha256"):
        raise ValueError("Worker executable checksum mismatch")
    return expected


def build(root: Path, runtime: Path, identity: dict, command) -> dict:
    # Never restore cached qualification reports or a worker executable as proof.
    package = runtime / "build/validation-worker"
    if package.exists():
        shutil.rmtree(package)
    locks = [digest(runtime / name) for name in LOCKS]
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
        env = dict(os.environ, BUILD_EXTENDED="0", BUILD_TARGET="", BUILD_PROFILE="")
        command("shared-runtime-validation-worker", sys.executable, runtime / "modules/ci/run.py",
                "--profile", "validation-worker-platform", "--action", "validation-worker-build", env=env)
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
    finally:
        if source_local.is_dir():
            shutil.copytree(source_local, source_cache, dirs_exist_ok=True)
        if target.is_dir():
            if cached_target.exists():
                shutil.rmtree(cached_target)
            target.rename(cached_target)


def embedded_identity(binary: Path) -> dict:
    return json.loads(subprocess.check_output([str(binary.resolve()), "--validation-identity-json"],
                                              encoding="utf-8", timeout=15))


def qualify(root: Path, binary: Path, identity: dict) -> dict:
    manifest = json.loads((root / "build/validation-worker.json").read_text(encoding="utf-8"))
    worker_identity = verify_worker(binary.parent, manifest, identity)
    if embedded_identity(binary) != worker_identity:
        raise ValueError("Remote binary does not embed the qualified worker identity")
    # Use the actual compiled Remote binary, actual supervised worker and model
    # grant. No separate fake adapter or alternate source evaluation route.
    proof = json.loads(subprocess.check_output([str(binary.resolve()), "--validation-self-test"],
                                             encoding="utf-8", timeout=240))
    if (proof.get("result") != "passed" or proof.get("identity") != worker_identity
            or set(proof.get("cases", [])) != CASES):
        raise ValueError("Incomplete paired validation acceptance")
    proof["binary_sha256"] = digest(binary)
    proof["worker_sha256"] = manifest["executable_sha256"]
    proof["build_identity"] = identity
    (root / "build/validation-acceptance.json").write_text(json.dumps(proof, indent=2), encoding="utf-8")
    return proof


def verify_pair(root: Path, binary: Path, identity: dict) -> tuple[dict, dict]:
    manifest = json.loads((root / "build/validation-worker.json").read_text(encoding="utf-8"))
    expected = verify_worker(binary.parent, manifest, identity)
    proof = json.loads((root / "build/validation-acceptance.json").read_text(encoding="utf-8"))
    if (proof.get("result") != "passed" or proof.get("identity") != expected
            or set(proof.get("cases", [])) != CASES or proof.get("build_identity") != identity
            or proof.get("binary_sha256") != digest(binary)
            or proof.get("worker_sha256") != manifest["executable_sha256"]):
        raise ValueError("Missing or mismatched paired validation acceptance")
    if embedded_identity(binary) != expected:
        raise ValueError("Packaged Remote validation identity mismatch")
    return manifest, proof
