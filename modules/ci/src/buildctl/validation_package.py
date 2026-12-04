"""Build the validation worker from the exact pinned runtime and verify the actual pair."""
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib

NAME = "forge-validation-worker" + (".exe" if os.name == "nt" else "")
CASES = {"private-denied", "syntax-error", "guessed-api", "valid-model", "stale-denied", "no-cad-run"}
LOCKS = ("Cargo.lock", "experiments/wasm-forge-fixtures/Cargo.lock", "experiments/wasmtime-probe/Cargo.lock")


def digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def verify_worker(root: Path, manifest: dict, identity: dict, lock_hashes=None) -> dict:
    if (manifest.get("schema") != 1 or manifest.get("result") != "passed"
            or manifest.get("executable") != NAME):
        raise ValueError("Unqualified validation worker package")
    expected = verify_identity(manifest, identity)
    if lock_hashes is not None and manifest.get("lock_sha256") != lock_hashes:
        raise ValueError("Worker lock identity mismatch")
    binary = root / NAME
    if not binary.is_file() or digest(binary) != manifest.get("executable_sha256"):
        raise ValueError("Worker executable checksum mismatch")
    return expected


def verify_identity(manifest: dict, identity: dict) -> dict:
    expected = manifest.get("identity", {})
    if (not isinstance(expected, dict) or set(expected) !=
            {"runtime_revision", "forge_step", "forge_revision", "guest_sha256"}
            or expected["runtime_revision"] != identity["runtime"]["revision"]
            or expected["forge_step"] != identity["forge"]["step"]
            or expected["forge_revision"] != identity["forge"]["revision"]
            or not re.fullmatch(r"[0-9a-f]{64}", str(expected["guest_sha256"]))):
        raise ValueError("Validation Forge/runtime identity mismatch")
    return expected


@contextmanager
def cached_runtime(root: Path, runtime: Path, identity: dict, names):
    # Cache build inputs only; no qualification report or executable is restored.
    cache = root / ".cache/validation-worker-targets" / identity["runtime"]["revision"]
    cache.mkdir(parents=True, exist_ok=True)
    local = runtime / ".cache"
    local.mkdir(exist_ok=True)
    source_cache = cache / "python-sources"
    source_local = local / "python-sources"
    if source_cache.is_dir():
        shutil.copytree(source_cache, source_local, dirs_exist_ok=True)
    try:
        for name in names:
            if (cache / name).is_dir() and not (local / name).exists():
                (cache / name).rename(local / name)
        yield
    finally:
        if source_local.is_dir():
            shutil.copytree(source_local, source_cache, dirs_exist_ok=True)
        for name in names:
            if (local / name).is_dir():
                if (cache / name).exists():
                    shutil.rmtree(cache / name)
                (local / name).rename(cache / name)


def build(root: Path, runtime: Path, identity: dict, command) -> dict:
    # Never restore cached qualification reports or a worker executable as proof.
    package = runtime / "build/validation-worker"
    if package.exists():
        shutil.rmtree(package)
    locks = [digest(runtime / name) for name in LOCKS]
    with cached_runtime(root, runtime, identity, ("wasm-forge-target", "wasmtime-probe-target")):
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


def build_guest(root: Path, runtime: Path, identity: dict, command):
    # Prepare the exact shared guest once; do not build a native worker.
    manifest_path = runtime / "build/validation-guest.json"
    manifest_path.unlink(missing_ok=True)
    locks = [digest(runtime / name) for name in LOCKS]
    verify_linked_lock(root / "Cargo.lock", runtime / LOCKS[2])
    with cached_runtime(root, runtime, identity, ("wasm-forge-target",)):
        env = dict(os.environ, BUILD_EXTENDED="0", BUILD_TARGET="", BUILD_PROFILE="")
        command("shared-runtime-validation-guest", sys.executable, runtime / "modules/ci/run.py",
                "--profile", "validation-guest", "--action", "validation-guest-build", env=env)
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        guest, expected = verify_guest(runtime / "build", manifest, identity, locks)
        if locks != [digest(runtime / name) for name in LOCKS]:
            raise ValueError("Guest build changed pinned locks")
        (root / "build/validation-guest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
        return expected, guest.resolve()


def verify_guest(root: Path, manifest: dict, identity: dict, locks):
    if (set(manifest) != {"schema", "guest", "identity", "lock_sha256"}
            or manifest["schema"] != 1 or manifest["guest"] != "forge_source_input.wasm"
            or manifest["lock_sha256"] != locks):
        raise ValueError("Unexpected validation guest manifest")
    expected = verify_identity(manifest, identity)
    guest = root / manifest["guest"]
    if not guest.is_file() or digest(guest) != expected["guest_sha256"]:
        raise ValueError("Validation guest checksum mismatch")
    return guest, expected


def verify_linked_lock(product: Path, host: Path):
    def identities(path):
        return {(p["name"], p["version"], p.get("source"), p.get("checksum"))
                for p in tomllib.loads(path.read_text(encoding="utf-8"))["package"] if "source" in p}
    missing = identities(host) - identities(product)
    if missing:
        raise ValueError(f"Linked host lock identities changed: {sorted(missing)}")


def qualify_linked(root: Path, binary: Path, identity: dict) -> dict:
    manifest = json.loads((root / "build/validation-guest.json").read_text(encoding="utf-8"))
    expected = verify_identity(manifest, identity)
    # Copy only the actual linked binary into a new private directory. No
    # installed sibling executable, guest file, or system Python is supplied.
    with tempfile.TemporaryDirectory() as directory:
        isolated = Path(directory) / binary.name
        shutil.copy2(binary, isolated)
        if (isolated.parent / NAME).exists() or digest(isolated) != digest(binary):
            raise ValueError("Unexpected sibling or changed linked binary")
        if embedded_identity(isolated) != expected:
            raise ValueError("Linked validation guest identity mismatch")
        start = time.monotonic()
        proof = json.loads(subprocess.check_output([str(isolated), "--validation-self-test"],
                                                  cwd=directory, encoding="utf-8", timeout=240))
        elapsed = time.monotonic() - start
        if (proof.get("result") != "passed" or proof.get("identity") != expected
                or set(proof.get("cases", [])) != CASES):
            raise ValueError("Incomplete linked validation acceptance")
        if sorted(p.name for p in Path(directory).iterdir()) != [binary.name]:
            raise ValueError("Linked validation created unexpected files")
    proof.update(binary_sha256=digest(binary), build_identity=identity, no_sibling=True,
                 binary_bytes=binary.stat().st_size, self_test_seconds=round(elapsed, 3))
    (root / "build/linked-validation-acceptance.json").write_text(json.dumps(proof, indent=2), encoding="utf-8")
    return proof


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
