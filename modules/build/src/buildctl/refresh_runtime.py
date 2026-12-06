"""Prepare one coherent Runtime pin and standard Cargo lock update for review."""

import argparse
import re
import subprocess
import tempfile
import tomllib
from pathlib import Path

import yaml

from .runtime_dependency import check_lock, checkout

REPOSITORY = "brainboxemb/lib.rs.cad.forge.runtime"
URL = f"https://github.com/{REPOSITORY}.git"
HOST = "forge-wasmtime-probe"
MANIFESTS = ("ci.yml", "Cargo.toml", "tests/wasm-cad/Cargo.toml")
LOCKS = ("Cargo.lock", "tests/wasm-cad/Cargo.lock")
FILES = (*MANIFESTS, *LOCKS)


def main() -> int:
    """Prepare a reviewed update; never commit, merge or publish it."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--revision", required=True, help="Qualified full Runtime SHA")
    parser.add_argument("--apply", action="store_true", help="Apply the reviewed diff")
    args = parser.parse_args()
    result = prepare(Path.cwd(), args.revision, args.apply)
    print(result["diff"], end="")
    print(f"Runtime {result['status']}: {result['revision']}")
    return 0


def prepare(root: Path, revision: str, apply: bool = False) -> dict:
    """Resolve both Cargo graphs in isolation, then optionally apply five files."""
    root = root.resolve()
    _revision(revision)
    _clean(root)
    base = _git(root, "rev-parse", "HEAD").strip()
    originals = _files(root)
    old = _check_pins(originals)
    if revision == old:
        return {"status": "unchanged", "revision": revision, "diff": ""}
    with tempfile.TemporaryDirectory(prefix="remote-runtime-refresh-") as directory:
        work = Path(directory) / "candidate"
        _git(root, "worktree", "add", "--detach", "--quiet", str(work), base)
        try:
            if _files(work) != originals:
                raise ValueError("Candidate checkout differs from the clean inputs")
            manifests = {}
            for name in MANIFESTS:
                if originals[name].count(old.encode()) != 1:
                    raise ValueError(f"Expected one revision declaration in {name}")
                manifests[name] = originals[name].replace(
                    old.encode(), revision.encode()
                )
                (work / name).write_bytes(manifests[name])
            runtime = checkout(work, {"repository": REPOSITORY, "revision": revision})
            for manifest in MANIFESTS[1:]:
                _cargo(work, "update", "--manifest-path", manifest, "--package", HOST)
            candidate = _files(work)
            if any(candidate[name] != data for name, data in manifests.items()):
                raise ValueError("Cargo changed a prepared manifest")
            if _check_pins(candidate) != revision:
                raise ValueError(
                    "Cargo resolution did not retain the requested revision"
                )
            for name in LOCKS:
                if _normalized_lock(originals[name], old) != _normalized_lock(
                    candidate[name], revision
                ):
                    raise ValueError(f"Review unrelated dependency changes in {name}")
            check_lock(work, runtime)
            for manifest in MANIFESTS[1:]:
                _cargo(
                    work,
                    "metadata",
                    "--locked",
                    "--format-version",
                    "1",
                    "--manifest-path",
                    manifest,
                )
            if _files(work) != candidate:
                raise ValueError("Locked metadata changed the prepared candidate")
            changed = set(_git(work, "diff", "HEAD", "--name-only").splitlines())
            if changed != set(FILES):
                raise ValueError("Unexpected candidate file changes")
            diff = _git(work, "diff", "HEAD", "--", *FILES)
        finally:
            _git(root, "worktree", "remove", "--force", str(work))
    _clean(root)
    if _git(root, "rev-parse", "HEAD").strip() != base or _files(root) != originals:
        raise ValueError("Caller inputs changed during preparation")
    if apply:
        _apply(root, originals, candidate)
    return {
        "status": "applied" if apply else "candidate",
        "revision": revision,
        "diff": diff,
    }


def _revision(value: str) -> None:
    if not isinstance(value, str) or not re.fullmatch(r"[a-f0-9]{40}", value):
        raise ValueError("Runtime revision must be a full immutable commit SHA")


def _files(root: Path) -> dict[str, bytes]:
    return {name: (root / name).read_bytes() for name in FILES}


def _clean(root: Path) -> None:
    if _git(root, "status", "--porcelain", "--untracked-files=normal").strip():
        raise ValueError("Commit or restore pending changes before preparing an update")


def _source(revision: str) -> str:
    return f"git+{URL}?rev={revision}#{revision}"


def _check_pins(files: dict[str, bytes]) -> str:
    config = yaml.safe_load(files[MANIFESTS[0]])["shared_runtime"]
    revision = config["revision"]
    _revision(revision)
    if config["repository"] != REPOSITORY:
        raise ValueError("Unexpected Runtime repository")
    root = tomllib.loads(files[MANIFESTS[1]].decode())
    tests = tomllib.loads(files[MANIFESTS[2]].decode())
    host = root["workspace"]["dependencies"]["forge-wasm-host"]
    test_host = tests["dependencies"][HOST]
    if host["package"] != HOST or any(
        item["git"] != URL or item["rev"] != revision for item in (host, test_host)
    ):
        raise ValueError("Inconsistent Runtime manifest pins")
    for name in LOCKS:
        packages = tomllib.loads(files[name].decode())["package"]
        hosts = [row for row in packages if row["name"] == HOST]
        if len(hosts) != 1 or hosts[0].get("source") != _source(revision):
            raise ValueError(f"Inconsistent Runtime lock pin: {name}")
    return revision


def _normalized_lock(data: bytes, revision: str) -> dict:
    """Ignore only the reviewed Runtime Git revision, not graph or checksums."""
    lock = tomllib.loads(data.decode())
    source = _source(revision)
    query = source.split("#", 1)[0]
    for package in lock["package"]:
        if package.get("source") == source:
            package["source"] = "runtime-revision"
        if "dependencies" in package:
            package["dependencies"] = sorted(
                value.replace(source, "runtime-revision").replace(
                    query, "runtime-revision"
                )
                for value in package["dependencies"]
            )
    lock["package"].sort(
        key=lambda row: (row["name"], row["version"], row.get("source", ""))
    )
    return lock


def _apply(
    root: Path, originals: dict[str, bytes], candidate: dict[str, bytes]
) -> None:
    written = []
    try:
        for name in FILES:
            written.append(name)
            (root / name).write_bytes(candidate[name])
    except OSError:
        for name in written:
            (root / name).write_bytes(originals[name])
        raise


def _git(root: Path, *args: str) -> str:
    return subprocess.check_output(
        ["git", "-C", str(root), *args], text=True, timeout=180
    )


def _cargo(root: Path, *args: str) -> None:
    subprocess.run(
        ["cargo", *args], cwd=root, check=True, stdout=subprocess.DEVNULL, timeout=600
    )


if __name__ == "__main__":
    raise SystemExit(main())
