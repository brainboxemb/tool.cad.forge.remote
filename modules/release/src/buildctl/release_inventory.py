"""Immutable source and lock identity; not build, licensing or release evidence."""

import argparse
import hashlib
import json
import re
import subprocess
import tomllib
from collections.abc import Callable
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[4]
INPUTS = (
    "Cargo.toml",
    "rust-toolchain.toml",
    "ci.yml",
    "build.yml",
    ".github/workflows/ci.yml",
    ".github/workflows/build.yml",
    ".github/actions/build/action.yml",
    "requirements-build.txt",
    "LICENSE",
    "NOTICE.md",
    "LICENSES/solidcraft-MIT.txt",
    "LICENSES/subc-jobobject-MIT.txt",
    "CHANGELOG.md",
    "docs/release.md",
    "docs/user_manual.md",
    "docs/developer_manual.md",
)
SHA = re.compile(r"[0-9a-f]{40}\Z")
DIGEST = re.compile(r"[0-9a-f]{64}\Z")


def inventory(root: Path, revision: str) -> dict:
    """Read only immutable Git objects, independent of dirty working inputs."""
    if not SHA.fullmatch(revision):
        raise ValueError("Expected a complete immutable Git commit")
    resolved = (
        _git(root, "rev-parse", "--verify", revision + "^{commit}").decode().strip()
    )
    if resolved != revision:
        raise ValueError("Revision is not the exact commit")
    return describe(revision, lambda path: _git(root, "show", f"{revision}:{path}"))


def describe(revision: str, read: Callable[[str], bytes]) -> dict:
    """Describe the product workspace and separately locked compatibility tests."""
    data = {path: read(path) for path in INPUTS}
    config = yaml.safe_load(data["ci.yml"])
    runtime = config["shared_runtime"]
    if (
        runtime["repository"] != "brainboxemb/lib.rs.cad.forge.runtime"
        or not SHA.fullmatch(runtime["revision"])
        or runtime["revision"] == "0" * 40
    ):
        raise ValueError("Invalid shared Runtime identity")
    toolchain = tomllib.loads(data["rust-toolchain.toml"].decode())["toolchain"][
        "channel"
    ]
    if toolchain != config["toolchain"]["rust"]:
        raise ValueError("Toolchain differs from CI pin")
    assets = config["toolchain"]["host"]
    if set(assets) != {"linux", "windows", "macos"}:
        raise ValueError("Missing SolidCraft target")
    for asset in assets.values():
        if not DIGEST.fullmatch(asset["sha256"]):
            raise ValueError("Invalid SolidCraft asset checksum")
    manifest = tomllib.loads(data["Cargo.toml"].decode())
    product = _package(manifest)
    if product["name"] != "forge-cad-remote" or product["license"] != "MIT":
        raise ValueError("Unexpected application package identity")
    if manifest.get("workspace", {}).get("members", []) not in ([], ["."]):
        raise ValueError("Update inventory for additional workspace members")
    lock = _lock(read("Cargo.lock"), "Cargo.lock", product)
    runtime_rows = [p for p in lock["locked_packages"] if p["name"] == "forge-runtime"]
    if len(runtime_rows) != 1 or "source" in runtime_rows[0]:
        raise ValueError(
            "Expected pinned local Runtime dependency; review Git migration"
        )
    harness_path = "tests/wasm-cad/Cargo.toml"
    harness_bytes = read(harness_path)
    harness_manifest = tomllib.loads(harness_bytes.decode())
    harness = _package(harness_manifest, require_license=False)
    if harness["name"] != "forge-wasm-cad-qualification":
        raise ValueError("Unexpected qualification package")
    harness_lock = _lock(
        read("tests/wasm-cad/Cargo.lock"), "tests/wasm-cad/Cargo.lock", harness
    )
    host = harness_manifest["dependencies"]["forge-wasmtime-probe"]
    url = f"https://github.com/{runtime['repository']}.git"
    expected_source = f"git+{url}?rev={runtime['revision']}#{runtime['revision']}"
    host_rows = [
        p
        for p in harness_lock["locked_packages"]
        if p["name"] == "forge-wasmtime-probe"
    ]
    product_hosts = [
        p for p in lock["locked_packages"] if p["name"] == "forge-wasmtime-probe"
    ]
    if len(product_hosts) != 1 or product_hosts[0].get("source") != expected_source:
        raise ValueError(
            "Optional product host does not resolve the exact Runtime Git revision"
        )
    if (
        host.get("git") != url
        or host.get("rev") != runtime["revision"]
        or "path" in host
        or len(host_rows) != 1
        or host_rows[0].get("source") != expected_source
    ):
        raise ValueError(
            "Qualification host does not resolve the exact Runtime Git revision"
        )
    return {
        "schema": 2,
        "kind": "source-inventory",
        "remote_revision": revision,
        "application": product,
        "rust_toolchain": toolchain,
        "runtime": {**runtime, "package": runtime_rows[0]},
        "solidcraft": {"target": config["toolchain"]["solidcraft"], "assets": assets},
        "input_sha256": {path: _sha(content) for path, content in sorted(data.items())},
        "workspace": {
            **lock,
            "members": [
                {
                    "manifest": "Cargo.toml",
                    "manifest_sha256": _sha(data["Cargo.toml"]),
                    "package": product,
                }
            ],
        },
        "qualification_only": [
            {
                **harness_lock,
                "manifest": harness_path,
                "manifest_sha256": _sha(harness_bytes),
                "package": harness,
            }
        ],
        "limitations": [
            "Immutable source and lock identity only; not an artifact, build or qualification report.",
            "Locked packages include optional and other-platform dependencies; not a linked-binary SBOM.",
            "Runtime frozen source/guest and license evidence must come from the exact pinned Runtime.",
            "No redistribution rights, artifact checksum or release authorization inferred.",
        ],
    }


def main() -> None:
    """Write the source inventory for the requested immutable Git revision."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--revision", help="Exact commit SHA; defaults to checked-out HEAD"
    )
    args = parser.parse_args()
    revision = args.revision or _git(ROOT, "rev-parse", "HEAD").decode().strip()
    result = inventory(ROOT, revision)
    out = ROOT / "build/release-inventory.json"
    out.parent.mkdir(exist_ok=True)
    temporary = out.with_suffix(".tmp")
    temporary.write_bytes(
        (json.dumps(result, indent=2, sort_keys=True) + "\n").encode()
    )
    temporary.replace(out)
    print(
        f"Recorded {len(result['workspace']['locked_packages'])} product lock identities and "
        f"{len(result['qualification_only'][0]['locked_packages'])} test-only lock identities; "
        "not release evidence"
    )


def _package(manifest: dict, require_license: bool = True) -> dict:
    package = manifest["package"]
    common = manifest.get("workspace", {}).get("package", {})
    result = {}
    for key in ("name", "version", "license"):
        if key == "license" and not require_license and key not in package:
            continue
        value = package.get(key)
        if isinstance(value, dict):
            if value != {"workspace": True} or key not in common:
                raise ValueError(f"Unresolved workspace package metadata: {key}")
            value = common[key]
        if not isinstance(value, str) or not value:
            raise ValueError(f"Invalid package metadata: {key}")
        result[key] = value
    return result


def _lock(data: bytes, path: str, member: dict) -> dict:
    rows = tomllib.loads(data.decode())["package"]
    packages = [
        {
            key: row[key]
            for key in ("name", "version", "source", "checksum")
            if key in row
        }
        for row in rows
    ]
    packages.sort(key=lambda row: (row["name"], row["version"], row.get("source", "")))
    if (
        sum(
            p["name"] == member["name"]
            and p["version"] == member["version"]
            and "source" not in p
            for p in packages
        )
        != 1
    ):
        raise ValueError(f"Package identity not present in {path}")
    return {"lock": path, "lock_sha256": _sha(data), "locked_packages": packages}


def _git(root: Path, *args: str) -> bytes:
    return subprocess.check_output(["git", "-C", str(root), *args], timeout=30)


def _sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


if __name__ == "__main__":
    main()
