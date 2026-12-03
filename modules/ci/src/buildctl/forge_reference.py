"""Check the exact generated upstream artifact against the frozen runtime identity."""
import hashlib
import json


def verify(root, runtime, identity):
    folder = root / "src/forge_reference"
    provenance = json.loads((folder / "provenance.json").read_text(encoding="utf-8"))
    raw = (folder / "modeling.json").read_bytes()
    blob = hashlib.sha1(f"blob {len(raw)}\0".encode("ascii") + raw).hexdigest()
    data = json.loads(raw)
    manifest = json.loads((runtime / "runtime/sources.json").read_text(encoding="utf-8"))["forge"]
    expected = {"repository": manifest["repo"], "revision": manifest["commit"],
                "step": manifest["step"], "package_version": manifest["package_version"]}
    if blob != provenance["modeling_blob"]:
        raise ValueError(f"Embedded modeling contract Git blob mismatch: expected {provenance['modeling_blob']}, got {blob}")
    if (provenance["schema"] != 1 or data["schema"] != 1 or
            provenance["forge"] != expected or identity != expected or
            data["step"] != expected["step"]):
        raise ValueError("Embedded modeling contract differs from pinned Forge identity")
    operations = data["operations"]
    if (len(operations) != provenance["operations"] or
            len({op["id"] for op in operations}) != len(operations) or
            len(data["geometry_types"]) != provenance["geometry_types"]):
        raise ValueError("Incomplete modeling contract")
    return {"result": "passed", **provenance,
            "modeling_sha256": hashlib.sha256(raw).hexdigest()}
