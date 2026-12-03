"""Verify bundled example bytes and identity against the pinned runtime source manifest."""
import hashlib
import json


def verify(root, runtime, identity):
    data = json.loads((root / "src/forge_reference/examples.json").read_text(encoding="utf-8"))
    manifest = json.loads((runtime / "runtime/sources.json").read_text(encoding="utf-8"))["forge"]
    expected = {"repository": manifest["repo"], "revision": manifest["commit"],
                "step": manifest["step"], "package_version": manifest["package_version"]}
    if data["schema"] != 1 or data["forge"] != expected or identity != expected:
        raise ValueError("Embedded Forge reference identity differs from pinned source; refresh explicitly")
    inventory = {row["path"]: row for row in manifest["fixtures"]}
    seen = set()
    for example in data["examples"]:
        row = inventory[example["path"]]
        source = example["source"].encode("utf-8")
        blob = hashlib.sha1(f"blob {len(source)}\0".encode("ascii") + source).hexdigest()
        if (example["name"] in seen or row["target"] != example["name"] + "/model.py"
                or example["blob"] != row["blob"] or blob != row["blob"]
                or example["bytes"] != row["bytes"] or len(source) != row["bytes"]):
            raise ValueError("Embedded Forge reference bytes differ from pinned fixture")
        seen.add(example["name"])
    if len(seen) != 14:
        raise ValueError("Incomplete embedded example selection")
    return {"result": "passed", "forge": expected, "examples": sorted(seen)}
