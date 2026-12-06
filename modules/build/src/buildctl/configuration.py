"""Read the stable CI contract and the small, checked-in build selection."""

from pathlib import Path

import yaml


def read_config(path: Path) -> dict:
    """Read and validate the stable CI policy and selected checkout profile."""
    path = Path(path)
    selection = yaml.safe_load(path.read_text(encoding="utf-8"))
    config = yaml.safe_load(path.with_name("ci.yml").read_text(encoding="utf-8"))
    if not isinstance(config, dict) or config.get("schema") != 1:
        raise ValueError("Unsupported CI schema")
    if (
        not isinstance(selection, dict)
        or selection.get("schema") != 1
        or set(selection) - {"schema", "profile"}
    ):
        raise ValueError("build.yml may select a profile, not redefine CI")
    profile = selection.get("profile", config["default_profile"])
    if profile not in config["profiles"]:
        raise ValueError(f"Unknown selected profile: {profile}")
    return {**config, "selected_profile": profile}
