"""Generic runner setup and GitHub outputs derived from root ci.yml."""
import hashlib
import json
from pathlib import Path
import platform
import subprocess


def runner_plan(root: Path, config: dict, plan: dict) -> dict:
    policy = config["runner"]
    selected = set(plan["actions"])
    fingerprint = hashlib.sha256()
    for name in policy.get("cache_inputs", []):
        fingerprint.update(name.encode("utf-8") + b"\0" + (root / name).read_bytes())
    cache_paths = []
    for group in policy.get("input_caches", []):
        if selected.intersection(group["actions"]):
            cache_paths.extend(group["paths"])
    artifact = policy.get("artifact", {})
    paths = artifact.get("paths", []) if selected.intersection(artifact.get("actions", [])) else []
    return {**plan, "rust_enabled": bool(selected.intersection(policy["rust_actions"])),
            "rust": config["toolchain"]["rust"], "input_key": fingerprint.hexdigest(),
            "cache_paths": list(dict.fromkeys(cache_paths)),
            "evidence_paths": policy["evidence_paths"], "artifact_paths": paths,
            "artifact_name": artifact.get("name", "build")}


def prepare_runner(config: dict, plan: dict) -> None:
    if platform.system() != "Linux":
        return
    selected = set(plan["actions"])
    packages = []
    for group in config["runner"].get("linux_packages", []):
        if selected.intersection(group["actions"]):
            packages.extend(group["packages"])
    if packages:
        subprocess.run(["sudo", "apt-get", "update"], check=True)
        subprocess.run(["sudo", "apt-get", "install", "-y", *dict.fromkeys(packages)], check=True)


def write_outputs(path: Path, plan: dict) -> None:
    with path.open("a", encoding="utf-8") as output:
        for key in ("profile", "secondary_profile", "cache_lane", "rust", "input_key", "artifact_name"):
            value = str(plan[key])
            if "\n" in value or "\r" in value:
                raise ValueError("Invalid scalar output")
            output.write(f"{key}={value}\n")
        output.write(f"matrix={json.dumps(plan['matrix'])}\n")
        output.write(f"rust_enabled={str(plan['rust_enabled']).lower()}\n")
        for key in ("cache_paths", "evidence_paths", "artifact_paths"):
            values = plan[key]
            if any("\n" in value or "\r" in value or value == "END_PATHS" for value in values):
                raise ValueError("Invalid path output")
            output.write(f"{key}<<END_PATHS\n" + "\n".join(values) + "\nEND_PATHS\n")
