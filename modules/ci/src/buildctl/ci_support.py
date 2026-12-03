"""Generic runner setup and GitHub outputs derived from root ci.yml."""
import hashlib
import json
from pathlib import Path
import platform
import subprocess
import time


def ci_profile(config: dict, requested: str, extended: bool) -> str:
    """Normal PRs use build.yml; integration/release events use the stable extended policy."""
    if extended:
        if requested:
            raise ValueError("An extended build cannot override the configured profile")
        name = config.get("extended_profile")
        if name not in config["profiles"]:
            raise ValueError("Unknown or missing extended profile")
        return name
    return requested or config["selected_profile"]


def dispatch_profile(config: dict, requested: str, target: str) -> str:
    """Resolve an explicitly selected runner without a separate planning job."""
    profile = requested or config["selected_profile"]
    profiles = config["profiles"]
    if profile not in profiles:
        raise ValueError(f"Unknown profile: {profile}")
    if not target:
        return profile
    platforms = {"ubuntu-latest": "linux", "windows-latest": "windows",
                 "macos-latest": "macos"}
    if target not in platforms:
        raise ValueError(f"Unknown runner: {target}")
    actual = {"Linux": "linux", "Windows": "windows", "Darwin": "macos"}.get(platform.system())
    selected = platforms[target]
    if actual != selected:
        raise ValueError(f"Runner mismatch: requested {selected}, got {actual}")
    spec = profiles[profile]
    if selected == "linux":
        return profile
    if selected in spec["platforms"]:
        return spec["secondary_profile"]
    # A directly selected secondary profile is also a valid platform-only build.
    if any(selected in p["platforms"] and p.get("secondary_profile") == profile
           for p in profiles.values()):
        return profile
    raise ValueError(f"Profile {profile} does not support {selected}")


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
    rust_workspaces = [". -> target"]
    for group in policy.get("rust_workspaces", []):
        if selected.intersection(group["actions"]):
            rust_workspaces.extend(group["paths"])
    artifact = policy.get("artifact", {})
    paths = artifact.get("paths", []) if selected.intersection(artifact.get("actions", [])) else []
    return {**plan, "rust_enabled": bool(selected.intersection(policy["rust_actions"])),
            "rust": config["toolchain"]["rust"], "input_key": fingerprint.hexdigest(),
            "cache_paths": list(dict.fromkeys(cache_paths)),
            "rust_workspaces": list(dict.fromkeys(rust_workspaces)),
            "evidence_paths": policy["evidence_paths"], "artifact_paths": paths,
            "artifact_name": artifact.get("assistant_name",artifact.get("name","build")) if "package-assistant-preview" in selected else artifact.get("name", "build")}


def prepare_runner(config: dict, plan: dict) -> dict:
    if platform.system() != "Linux":
        return {"requested_packages": 0, "missing_packages": 0}
    selected = set(plan["actions"])
    packages = []
    for group in config["runner"].get("linux_packages", []):
        if selected.intersection(group["actions"]):
            packages.extend(group["packages"])
    missing = []
    for package in dict.fromkeys(packages):
        status = subprocess.run(["dpkg-query", "-W", "-f=${db:Status-Status}", package],
                                capture_output=True, text=True, check=False)
        if status.returncode or status.stdout.strip() != "installed":
            missing.append(package)
    if missing:
        # Bound mirror stalls and avoid installing unrequested recommended packages.
        apt = ["sudo", "apt-get", "-o", "Acquire::Retries=2",
               "-o", "Acquire::http::Timeout=30", "-o", "Acquire::https::Timeout=30"]
        subprocess.run([*apt, "update"], check=True)
        subprocess.run([*apt, "install", "-y", "--no-install-recommends", *missing], check=True)
    return {"requested_packages": len(set(packages)), "missing_packages": len(missing)}


def provision_runner(root: Path, config: dict, plan: dict) -> None:
    """Record setup timing separately from the controller's actual build report."""
    started = time.monotonic()
    evidence = {"platform": platform.system(), "result": "failed"}
    try:
        evidence.update(prepare_runner(config, plan))
        evidence["result"] = "passed"
    finally:
        evidence["seconds"] = round(time.monotonic() - started, 3)
        output = root / "build"
        output.mkdir(exist_ok=True)
        (output / "runner-setup.json").write_text(json.dumps(evidence, indent=2), encoding="utf-8")


def write_outputs(path: Path, plan: dict) -> None:
    with path.open("a", encoding="utf-8") as output:
        for key in ("profile", "secondary_profile", "cache_lane", "rust", "input_key", "artifact_name"):
            value = str(plan[key])
            if "\n" in value or "\r" in value:
                raise ValueError("Invalid scalar output")
            output.write(f"{key}={value}\n")
        output.write(f"matrix={json.dumps(plan['matrix'])}\n")
        output.write(f"rust_enabled={str(plan['rust_enabled']).lower()}\n")
        for key in ("cache_paths", "evidence_paths", "artifact_paths", "rust_workspaces"):
            values = plan[key]
            if any("\n" in value or "\r" in value or value == "END_PATHS" for value in values):
                raise ValueError("Invalid path output")
            output.write(f"{key}<<END_PATHS\n" + "\n".join(values) + "\nEND_PATHS\n")
