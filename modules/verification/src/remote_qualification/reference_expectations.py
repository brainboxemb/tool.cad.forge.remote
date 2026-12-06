"""Independent ACP fixture expectations from the exact qualified contract bytes."""

import json
from collections import Counter
from pathlib import Path

from .paths import ROOT


def write_reference_expectations(directory: Path) -> None:
    """Write the exact reference expectations for independent native qualification."""
    folder = ROOT / "src/forge_reference"
    provenance = json.loads((folder / "provenance.json").read_text(encoding="utf-8"))
    data = json.loads((folder / "modeling.json").read_text(encoding="utf-8"))
    operations = data["operations"]
    counts = Counter(op["categories"][0]["id"] for op in operations)
    expected = {
        "forge": provenance["forge"],
        "operation_count": len(operations),
        "categories": [
            {"id": name, "count": count} for name, count in sorted(counts.items())
        ],
        "geometry_types": [g["name"] for g in data["geometry_types"]],
        "move_candidates": sorted(
            op["id"] for op in operations if op["name"] == "move"
        ),
        "extra_operations": [
            {"id": op["id"], "syntax": op["syntax"]}
            for op in operations
            if op["id"]
            in {
                "primitives3d.hole-compose",
                "primitives3d.hole-move",
                "features.loft",
                "features.revolve",
            }
        ],
    }
    (directory / "reference-expected.json").write_text(
        json.dumps(expected), encoding="utf-8"
    )
