"""Collect declared Cargo license metadata and notice hashes for review, not approval."""

import hashlib
import json
import subprocess
import tomllib
from pathlib import Path

from .release_inventory import ROOT, inventory

# These graphs describe the current distributed application and separate
# validation worker. The test-only CAD harness is not distributed.
GRAPHS = (
    (
        "native-desktop",
        "Cargo.toml",
        "Cargo.lock",
        "forge-cad-remote",
        ("desktop", "native-runtime"),
        "host",
    ),
    (
        "assistant-desktop",
        "Cargo.toml",
        "Cargo.lock",
        "forge-cad-remote",
        ("desktop", "native-runtime", "incoming-mcp"),
        "host",
    ),
    (
        "validation-worker",
        "crates/forge-runtime-host/Cargo.toml",
        "Cargo.lock",
        "forge-wasmtime-probe",
        ("validation-worker",),
        "host",
    ),
    (
        "validation-guest",
        "crates/forge-runtime-guest/Cargo.toml",
        "Cargo.lock",
        "forge-wasm-fixtures",
        ("source-input",),
        "wasm32-unknown-unknown",
    ),
)
MAX_NOTICE_BYTES = 1024 * 1024


def summarize_graph(
    metadata: dict, locked: list[dict], member: str | None = None
) -> list[dict]:
    """Resolve package identities against a single immutable lock inventory."""

    def identity(row):
        return row["name"], row["version"], row.get("source") or ""

    lock = {identity(row): row for row in locked}
    packages = {row["id"]: row for row in metadata["packages"]}
    graph = metadata["resolve"]
    nodes = {row["id"]: row for row in graph["nodes"]}
    if member is None:
        root = graph["root"]
    else:
        candidates = [
            p for p in metadata["workspace_members"] if packages[p]["name"] == member
        ]
        if len(candidates) != 1:
            raise ValueError(f"Expected exactly one workspace member: {member}")
        root = candidates[0]
    pending = [root]
    seen = set()
    rows = []
    while pending:
        package_id = pending.pop()
        if package_id in seen:
            continue
        seen.add(package_id)
        package = packages[package_id]
        node = nodes[package_id]
        pending.extend(dep["pkg"] for dep in node["deps"])
        key = identity(package)
        if key not in lock:
            raise ValueError(f"Resolved package not in committed lock: {key}")
        notices, declared_file = _notices(package)
        rows.append(
            {
                **lock[key],
                "features": sorted(node["features"]),
                "declared_license": package.get("license"),
                "declared_license_file": declared_file,
                "notice_files": notices,
                "repository": package.get("repository"),
            }
        )
    return sorted(rows, key=identity)


def collect(root: Path, runtime: Path) -> dict:
    """Collect immutable dependency licenses for the exact locked product graph."""
    revision = _git(root, "rev-parse", "HEAD").decode().strip()
    source = inventory(root, revision)
    runtime_revision = source["runtime"]["revision"]
    if _git(runtime, "rev-parse", "HEAD").decode().strip() != runtime_revision:
        raise ValueError("Runtime checkout differs from committed consumer pin")

    # Metadata reads working manifests; bind them and every relevant lock to
    # their exact committed bytes. Runtime owns one independently committed workspace lock.
    files = {
        root / "Cargo.toml": source["workspace"]["members"][0]["manifest_sha256"],
        root / "Cargo.lock": source["workspace"]["lock_sha256"],
    }
    for path in {
        "Cargo.toml",
        "Cargo.lock",
        "runtime/sources.json",
        *(p for row in GRAPHS[2:] for p in row[1:3]),
    }:
        files[runtime / path] = _sha(
            _git(runtime, "show", f"{runtime_revision}:{path}")
        )
    _verify_inputs(files)
    sources = json.loads((runtime / "runtime/sources.json").read_bytes())
    host = next(
        line.split(": ", 1)[1]
        for line in _command(root, ["rustc", "-vV"]).decode().splitlines()
        if line.startswith("host: ")
    )
    graphs = []
    try:
        for index, (name, manifest, lock_path, member, features, platform) in enumerate(
            GRAPHS
        ):
            directory = root if index < 2 else runtime
            target = host if platform == "host" else platform
            locked = tomllib.loads((directory / lock_path).read_text(encoding="utf-8"))[
                "package"
            ]
            locked = [
                {
                    k: row[k]
                    for k in ("name", "version", "source", "checksum")
                    if k in row
                }
                for row in locked
            ]
            command = [
                "cargo",
                "metadata",
                "--locked",
                "--format-version",
                "1",
                "--manifest-path",
                str(directory / manifest),
                "--filter-platform",
                target,
                "--no-default-features",
                "--features",
                ",".join(features),
            ]
            metadata = json.loads(_command(directory, command))
            rows = summarize_graph(metadata, locked, member)
            missing = [
                {
                    "name": row["name"],
                    "version": row["version"],
                    "source": row.get("source"),
                }
                for row in rows
                if not row["declared_license"] and not row["declared_license_file"]
            ]
            graphs.append(
                {
                    "name": name,
                    "repository": "remote" if index < 2 else "runtime",
                    "manifest": manifest,
                    "target": target,
                    "features": list(features),
                    "lock_sha256": files[directory / lock_path],
                    "packages": rows,
                    "missing_declared_license": missing,
                }
            )
            print(
                f"{name}: {len(rows)} resolved packages; "
                f"{len(missing)} lack declared licensing metadata",
                flush=True,
            )
    finally:
        _verify_inputs(files)
        if (
            _git(root, "rev-parse", "HEAD").decode().strip() != revision
            or _git(runtime, "rev-parse", "HEAD").decode().strip() != runtime_revision
        ):
            raise ValueError("Checkout revision changed during metadata collection")
    return {
        "schema": 2,
        "kind": "dependency-license-inventory",
        "remote_revision": revision,
        "runtime_revision": runtime_revision,
        "host_target": host,
        "forge": {
            k: sources["forge"][k]
            for k in ("repo", "step", "commit", "package_version")
        },
        "graphs": graphs,
        "limitations": [
            "Declared metadata and top-level notice file hashes only; not a legal review.",
            "Build and dev dependencies may be included; not a linked-binary SBOM.",
            "Frozen Python/Forge source rights and actual native asset notices require separate review.",
            "No package is automatically authorized for redistribution.",
        ],
    }


def main() -> None:
    """Write dependency license evidence for the current repository and Runtime checkout."""
    report = collect(ROOT, ROOT / ".deps/forge-runtime")
    path = ROOT / "build/dependency-licenses.json"
    path.parent.mkdir(exist_ok=True)
    temporary = path.with_suffix(".tmp")
    temporary.write_bytes(
        (json.dumps(report, indent=2, sort_keys=True) + "\n").encode()
    )
    temporary.replace(path)


def _notices(package: dict) -> tuple[list[dict], str | None]:
    root = Path(package["manifest_path"]).parent
    declared = package.get("license_file")
    # Cargo may return an absolute path. Report a relative name only; do not
    # follow paths escaping the package or read external symlinks.
    declared_name = None
    candidates = []
    if declared:
        path = root / declared
        try:
            declared_name = path.relative_to(root).as_posix()
        except ValueError:
            declared_name = "<outside package>"
        candidates.append(path)
    candidates.extend(
        path
        for path in root.iterdir()
        if path.name.upper().startswith(("LICENSE", "COPYING", "NOTICE", "COPYRIGHT"))
    )
    rows = {}
    for path in candidates:
        try:
            resolved = path.resolve(strict=True)
            relative = resolved.relative_to(root.resolve()).as_posix()
        except (OSError, ValueError):
            continue
        if not resolved.is_file() or resolved.stat().st_size > MAX_NOTICE_BYTES:
            continue
        rows[relative] = {
            "path": relative,
            "sha256": hashlib.sha256(resolved.read_bytes()).hexdigest(),
        }
    return [rows[key] for key in sorted(rows)], declared_name


def _verify_inputs(files: dict) -> None:
    for path, digest in files.items():
        if _sha(path.read_bytes()) != digest:
            raise ValueError(
                f"Working input differs from committed release identity: {path}"
            )


def _sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _git(root: Path, *args: str) -> bytes:
    return _command(root, ["git", "-C", str(root), *args])


def _command(root: Path, argv: list[str]) -> bytes:
    return subprocess.check_output(argv, cwd=root, timeout=600)


if __name__ == "__main__":
    main()
