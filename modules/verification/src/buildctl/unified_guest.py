"""Exact ABI 4 identity and single-embedding guards for the integrated preview."""

import hashlib
import json
from pathlib import Path


def identity(runtime: Path, build: dict) -> tuple[Path, dict, dict]:
    """Project one exact qualified guest into execution and validation identities."""
    guest = runtime / "build/forge_unified.wasm"
    manifest = json.loads(
        (runtime / "build/unified-guest.json").read_text(encoding="utf-8")
    )
    expected = {
        "schema": 1,
        "guest": guest.name,
        "identity": {
            "runtime_revision": build["runtime"]["revision"],
            "forge_revision": build["forge"]["revision"],
            "sha256": _digest(guest),
            "abi": 4,
        },
        "lock_sha256": _digest(runtime / "Cargo.lock"),
    }
    if manifest != expected or type(manifest["identity"]["abi"]) is not int:
        raise ValueError("Unified guest identity mismatch")
    execution = dict(expected, forge_step=build["forge"]["step"])
    validation = {
        "schema": 2,
        "guest": guest.name,
        "identity": {
            "runtime_revision": expected["identity"]["runtime_revision"],
            "forge_revision": expected["identity"]["forge_revision"],
            "forge_step": build["forge"]["step"],
            "guest_sha256": expected["identity"]["sha256"],
        },
        "lock_sha256": [expected["lock_sha256"]],
    }
    return guest, execution, validation


def verify_embedding(
    binary: Path,
    guest: Path,
    execution: dict,
    validation: dict,
    legacy: tuple[Path, ...],
) -> None:
    """Check exact product bytes once and reject embedded legacy fixture guests.

    The legacy paths are the separately built test-only modules, not product
    inputs. This checks known byte sequences; it is not a general executable
    format or arbitrary WASM module analyzer.
    """
    raw = binary.read_bytes()
    module = guest.read_bytes()
    sha = hashlib.sha256(module).hexdigest()
    if (
        not module.startswith(b"\0asm\1\0\0\0")
        or execution["identity"]["abi"] != 4
        or execution["guest"] != guest.name
        or validation["guest"] != guest.name
        or execution["identity"]["sha256"] != sha
        or validation["identity"]["guest_sha256"] != sha
        or execution["identity"]["runtime_revision"]
        != validation["identity"]["runtime_revision"]
        or execution["identity"]["forge_revision"]
        != validation["identity"]["forge_revision"]
        or execution["forge_step"] != validation["identity"]["forge_step"]
        or validation["lock_sha256"] != [execution["lock_sha256"]]
        or raw.count(module) != 1
    ):
        raise ValueError("Integrated preview does not embed one shared ABI 4 guest")
    for path in legacy:
        previous = path.read_bytes()
        if not previous or previous in raw:
            raise ValueError("Integrated preview embeds a legacy test-only guest")


def _digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()
