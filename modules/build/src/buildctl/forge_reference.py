"""Check exact upstream generated artifacts against the frozen runtime identity."""

import hashlib
import json
import re
from pathlib import Path


def verify(root: Path, runtime: Path, identity: dict) -> dict:
    """Verify generated modeling and qualification bytes against the exact frozen Forge identity."""
    folder = root / "src/forge_reference"
    provenance = json.loads((folder / "provenance.json").read_text(encoding="utf-8"))
    raw = (folder / "modeling.json").read_bytes()
    raw_manifest = (folder / "manifest.json").read_bytes()
    blob = _blob(raw)
    if blob != provenance["modeling_blob"]:
        raise ValueError(
            f"Embedded modeling contract Git blob mismatch: expected {provenance['modeling_blob']}, got {blob}"
        )
    if _blob(raw_manifest) != provenance["manifest_blob"]:
        raise ValueError("Embedded qualification manifest Git blob mismatch")
    data = json.loads(raw)
    evidence = json.loads(raw_manifest)
    manifest = json.loads(
        (runtime / "runtime/sources.json").read_text(encoding="utf-8")
    )["forge"]
    expected = {
        "repository": manifest["repo"],
        "revision": manifest["commit"],
        "step": manifest["step"],
        "package_version": manifest["package_version"],
    }
    if (
        provenance["schema"] != 2
        or data["schema"] != 1
        or provenance["forge"] != expected
        or identity != expected
        or data["step"] != expected["step"]
    ):
        raise ValueError(
            "Embedded modeling contract differs from pinned Forge identity"
        )
    # Archived source and original build source are distinct commits.
    # Their exact root tree equality was independently checked at acquisition.
    for key in ("build_revision", "build_source_revision", "source_tree"):
        if not re.fullmatch(r"[0-9a-f]{40}", provenance[key]):
            raise ValueError(f"Invalid source provenance: {key}")
    if (
        evidence["source_sha"] != provenance["build_source_revision"]
        or evidence["step"] != expected["step"]
        or evidence["result"] != "passed"
        or any(
            evidence["gates"].get(gate) != "passed"
            for gate in ("static", "unit", "integration", "docs", "backend")
        )
    ):
        raise ValueError(
            "Embedded qualification manifest differs from build provenance"
        )
    operations = data["operations"]
    if (
        len(operations) != provenance["operations"]
        or len({op["id"] for op in operations}) != len(operations)
        or len(data["geometry_types"]) != provenance["geometry_types"]
    ):
        raise ValueError("Incomplete modeling contract")
    return {
        "result": "passed",
        **provenance,
        "modeling_sha256": hashlib.sha256(raw).hexdigest(),
        "manifest_sha256": hashlib.sha256(raw_manifest).hexdigest(),
    }


def _blob(raw: bytes) -> str:
    return hashlib.sha1(f"blob {len(raw)}\0".encode("ascii") + raw).hexdigest()
