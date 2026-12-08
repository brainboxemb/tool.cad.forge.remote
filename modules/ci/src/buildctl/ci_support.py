"""Generic runner setup and GitHub outputs derived from root ci.yml."""

import hashlib
import json
import os
import platform
import re
import subprocess
import time
from collections.abc import Iterable
from pathlib import Path, PurePosixPath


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


def promotion_run(root: Path, plan: dict) -> int | None:
    """Reuse only an exact successful dev push for an internal main PR.

    The GitHub event binds both parents; the tree binds every committed input.
    GitHub's existing aggregate, profile marker and platform artifacts bind
    qualification. Missing evidence always means run the ordinary build.
    """
    if (
        os.environ.get("GITHUB_EVENT_NAME") != "pull_request"
        or not os.environ.get("GH_TOKEN")
        or not plan["matrix"]
    ):
        return None
    try:
        repo = os.environ["GITHUB_REPOSITORY"]
        pr = json.loads(
            Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8")
        )["pull_request"]
        head, base = pr["head"], pr["base"]
        if (
            head["ref"] != "dev"
            or base["ref"] != "main"
            or any(side["repo"]["full_name"] != repo for side in (head, base))
            or not all(re.fullmatch(r"[a-f0-9]{40}", s["sha"]) for s in (head, base))
        ):
            return None
        parents = _git(root, "show", "-s", "--format=%P", "HEAD").split()
        if parents != [base["sha"], head["sha"]]:
            return None
        if _git(root, "rev-parse", "HEAD^{tree}") != _git(
            root, "rev-parse", head["sha"] + "^{tree}"
        ):
            return None
        runs = _actions_api(
            repo,
            f"actions/runs?event=push&branch=dev&head_sha={head['sha']}&per_page=100",
        )["workflow_runs"]
        matches = [r for r in runs if r["path"] == ".github/workflows/ci.yml"]
        run = max(matches, key=lambda r: r["run_number"])
        if (
            run["event"] != "push"
            or run["head_branch"] != "dev"
            or run["head_sha"] != head["sha"]
            or run["repository"]["full_name"] != repo
            or run["head_repository"]["full_name"] != repo
            or run["status"] != "completed"
            or run["conclusion"] != "success"
            or run["run_attempt"] != 1
        ):
            return None
        run_id = run["id"]
        jobs = _actions_api(repo, f"actions/runs/{run_id}/jobs?per_page=100")["jobs"]
        names = {"plan", "verify (ubuntu-latest)", "ci"} | {
            f"qualify ({runner})" for runner in plan["matrix"]
        }
        if len(jobs) != len(names) or {job["name"] for job in jobs} != names:
            return None
        if any(job["conclusion"] != "success" for job in jobs):
            return None
        marker = f"Qualified {plan['profile']} / {plan['secondary_profile']}"
        aggregate = next(job for job in jobs if job["name"] == "ci")
        if not any(
            step["name"] == marker and step["conclusion"] == "success"
            for step in aggregate["steps"]
        ):
            return None
        artifacts = _actions_api(repo, f"actions/runs/{run_id}/artifacts?per_page=100")[
            "artifacts"
        ]
        platforms = {"windows-latest": "Windows", "macos-latest": "macOS"}
        required = {"evidence-Linux-X64"} | {
            f"evidence-{platforms[runner]}-X64" for runner in plan["matrix"]
        }
        retained = {
            a["name"]
            for a in artifacts
            if a["expired"] is False
            and a["size_in_bytes"] > 0
            and re.fullmatch(r"sha256:[a-f0-9]{64}", a.get("digest") or "")
            and a["workflow_run"]["id"] == run_id
            and a["workflow_run"]["head_sha"] == head["sha"]
        }
        return run_id if required <= retained else None
    except (
        OSError,
        ValueError,
        KeyError,
        TypeError,
        AttributeError,
        subprocess.SubprocessError,
    ):
        return None


def dispatch_profile(config: dict, requested: str, target: str) -> str:
    """Resolve an explicitly selected runner without a separate planning job."""
    profile = requested or config["selected_profile"]
    profiles = config["profiles"]
    if profile not in profiles:
        raise ValueError(f"Unknown profile: {profile}")
    if not target:
        return profile
    platforms = {
        "ubuntu-latest": "linux",
        "windows-latest": "windows",
        "macos-latest": "macos",
    }
    if target not in platforms:
        raise ValueError(f"Unknown runner: {target}")
    actual = {"Linux": "linux", "Windows": "windows", "Darwin": "macos"}.get(
        platform.system()
    )
    selected = platforms[target]
    if actual != selected:
        raise ValueError(f"Runner mismatch: requested {selected}, got {actual}")
    spec = profiles[profile]
    if selected == "linux":
        return profile
    if selected in spec["platforms"]:
        return spec["secondary_profile"]
    # A directly selected secondary profile is also a valid platform-only build.
    if any(
        selected in p["platforms"] and p.get("secondary_profile") == profile
        for p in profiles.values()
    ):
        return profile
    raise ValueError(f"Profile {profile} does not support {selected}")


def assistant_desktop(actions: Iterable[str]) -> bool:
    """The combined desktop/runtime feature graph is selected by Assistant gates."""
    return bool(
        set(actions).intersection(
            {
                "assistant-preview-linux",
                "assistant-preview-windows",
                "package-assistant-preview",
            }
        )
    )


def rust_cache_lane(actions: Iterable[str]) -> str:
    """Match the actual Cargo feature graph, independent of profile name/platform.

    Keep separate ordinary input-cache lanes for frozen sources and CAD archives.
    Cargo fingerprints still validate every dependency; no cached test evidence.
    """
    actions = set(actions)
    if "dependency-licenses" in actions:
        return "dependency-metadata"
    if "desktop-build" in actions:
        if "prepare-wasm-preview" in actions:
            return "full-wasm-v1"
        return "full" if assistant_desktop(actions) else "full-native-v1"
    if "prepare-linked-validation" in actions:
        return "ui-mcp-linked-v1"
    if "mcp-ui-build" in actions:
        return "ui-mcp-v1"
    if "ui-build" in actions:
        return "ui-desktop-v1"
    return "runtime" if "runtime" in actions else "core"


def runner_plan(root: Path, config: dict, plan: dict) -> dict:
    """Construct the runner and cache selection for the resolved actions."""
    policy = config["runner"]
    selected = set(plan["actions"])
    fingerprint = hashlib.sha256()
    for name in policy.get("cache_inputs", []):
        fingerprint.update(name.encode("utf-8") + b"\0" + (root / name).read_bytes())
    cache_paths = []
    for group in policy.get("input_caches", []):
        if selected.intersection(group["actions"]):
            cache_paths.extend(group["paths"])
    shared_input_key, shared_input_paths = _shared_input_cache(
        config, selected, cache_paths
    )
    rust_workspaces = [". -> target"]
    for group in policy.get("rust_workspaces", []):
        if selected.intersection(group["actions"]):
            rust_workspaces.extend(group["paths"])
    artifact = policy.get("artifact", {})
    paths = (
        artifact.get("paths", [])
        if selected.intersection(artifact.get("actions", []))
        else []
    )
    artifact_name = artifact.get("name", "build")
    if "package-assistant-preview" in selected:
        artifact_name = artifact.get("assistant_name", artifact_name)
        if "prepare-wasm-preview" in selected:
            artifact_name = artifact["integrated_name"]
    return {
        **plan,
        "rust_enabled": bool(selected.intersection(policy["rust_actions"])),
        "rust_cache_lane": rust_cache_lane(selected),
        "rust": config["toolchain"]["rust"],
        "input_key": fingerprint.hexdigest(),
        "cache_paths": list(dict.fromkeys(cache_paths)),
        "shared_input_key": shared_input_key,
        "shared_input_paths": shared_input_paths,
        "rust_workspaces": list(dict.fromkeys(rust_workspaces)),
        "evidence_paths": policy["evidence_paths"],
        "artifact_paths": paths,
        "artifact_name": artifact_name,
    }


def prepare_runner(config: dict, plan: dict) -> dict:
    """Prepare the selected runner's required toolchain and environment."""
    if platform.system() != "Linux":
        return {"requested_packages": 0, "missing_packages": 0}
    selected = set(plan["actions"])
    packages = []
    for group in config["runner"].get("linux_packages", []):
        if selected.intersection(group["actions"]):
            packages.extend(group["packages"])
    missing = []
    for package in dict.fromkeys(packages):
        status = subprocess.run(
            ["dpkg-query", "-W", "-f=${db:Status-Status}", package],
            capture_output=True,
            text=True,
            check=False,
        )
        if status.returncode or status.stdout.strip() != "installed":
            missing.append(package)
    if missing:
        # Bound mirror stalls and avoid installing unrequested recommended packages.
        apt = [
            "sudo",
            "apt-get",
            "-o",
            "Acquire::Retries=2",
            "-o",
            "Acquire::http::Timeout=30",
            "-o",
            "Acquire::https::Timeout=30",
        ]
        subprocess.run([*apt, "update"], check=True)
        subprocess.run(
            [*apt, "install", "-y", "--no-install-recommends", *missing], check=True
        )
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
        (output / "runner-setup.json").write_text(
            json.dumps(evidence, indent=2), encoding="utf-8"
        )


def write_outputs(path: Path, plan: dict) -> None:
    """Publish the resolved CI plan to the workflow output file."""
    with path.open("a", encoding="utf-8") as output:
        for key in (
            "profile",
            "secondary_profile",
            "cache_lane",
            "rust_cache_lane",
            "rust",
            "input_key",
            "shared_input_key",
            "artifact_name",
        ):
            value = str(plan[key])
            if "\n" in value or "\r" in value:
                raise ValueError("Invalid scalar output")
            output.write(f"{key}={value}\n")
        output.write(f"matrix={json.dumps(plan['matrix'])}\n")
        output.write(f"promotion_run={plan.get('promotion_run') or ''}\n")
        output.write(f"rust_enabled={str(plan['rust_enabled']).lower()}\n")
        for key in (
            "cache_paths",
            "shared_input_paths",
            "evidence_paths",
            "artifact_paths",
            "rust_workspaces",
        ):
            values = plan[key]
            if any(
                "\n" in value or "\r" in value or value == "END_PATHS"
                for value in values
            ):
                raise ValueError("Invalid path output")
            output.write(f"{key}<<END_PATHS\n" + "\n".join(values) + "\nEND_PATHS\n")


def _shared_input_cache(
    config: dict, selected: set, ordinary: list
) -> tuple[str, list]:
    """One optional exact, action-scoped cache independent of the profile lane."""
    group = config["runner"].get("shared_input_cache")
    if not group:
        return "", []
    # The unified guest also compiles the ABI4 qualification host. A legacy
    # guest-only cache cannot be updated after an immutable primary-key hit.
    unified = bool(selected.intersection(group.get("unified_actions", [])))
    if not unified and not selected.intersection(group["actions"]):
        return "", []
    paths = group["paths"]
    if not paths or len(set(paths)) != len(paths):
        raise ValueError("Invalid shared input cache paths")
    for path in paths:
        p = PurePosixPath(path)
        if (
            p.is_absolute()
            or ".." in p.parts
            or len(p.parts) < 2
            or p.parts[0] != ".cache"
            or "\\" in path
            or any(c in path for c in "*?[]")
        ):
            raise ValueError("Shared cache requires exact relative .cache paths")
        for other in ordinary:
            q = PurePosixPath(other)
            if p == q or p in q.parents or q in p.parents:
                raise ValueError("Shared and ordinary cache paths overlap")
    values = {}
    for field in group["identity"]:
        value = config
        for part in field.split("."):
            value = value[part]
        if not isinstance(value, str) or not value:
            raise ValueError("Shared cache identity must be a nonempty string")
        values[field] = value
    if not values:
        raise ValueError("Missing shared cache identity")
    identity = {"name": group["name"], "paths": paths, "identity": values}
    if unified:
        identity["variant"] = "unified-abi4"
    key = hashlib.sha256(
        json.dumps(identity, sort_keys=True).encode("utf-8")
    ).hexdigest()
    return key, paths


def _git(root: Path, *args: str) -> str:
    """Read immutable Git identity without modifying the checkout."""
    return subprocess.check_output(
        ["git", *args], cwd=root, text=True, timeout=10
    ).strip()


def _actions_api(repo: str, endpoint: str) -> dict:
    """Read the repository's existing Actions metadata using GitHub CLI."""
    return json.loads(
        subprocess.check_output(
            ["gh", "api", f"repos/{repo}/{endpoint}"], text=True, timeout=20
        )
    )
