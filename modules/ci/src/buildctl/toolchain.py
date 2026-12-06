"""Isolate the declared compiler in a disposable GitHub runner."""

import argparse
from collections.abc import Mapping
import os
import subprocess
from pathlib import Path


def configure(env: Mapping[str, str]) -> Path:
    """Write a deterministic runner-local Rustup home for subsequent steps."""
    if env.get("GITHUB_ACTIONS") != "true":
        raise ValueError("Toolchain isolation is only for GitHub Actions runners")
    root = Path(env["RUNNER_TEMP"])
    if not root.is_absolute() or not root.is_dir():
        raise ValueError("Invalid runner temporary directory")
    home = root / "forge-rustup"
    if any(c in str(home) for c in "\r\n"):
        raise ValueError("Invalid Rustup home")
    home.mkdir(exist_ok=False)
    with Path(env["GITHUB_ENV"]).open("a", encoding="utf-8") as output:
        output.write(f"RUSTUP_HOME={home}\n")
    return home


def verify(env: Mapping[str, str]) -> None:
    """Reject an unexpected compiler/toolchain before restoring Rust cache."""
    version = env["BUILD_RUST_VERSION"]
    expected_home = Path(env["RUNNER_TEMP"]) / "forge-rustup"
    if Path(env["RUSTUP_HOME"]) != expected_home:
        raise ValueError("Rustup home is not isolated")
    versions = subprocess.check_output(
        ["rustup", "toolchain", "list"], text=True
    ).splitlines()
    toolchains = [line.split()[0] for line in versions if line.strip()]
    if len(toolchains) != 1 or not (
        toolchains[0] == version or toolchains[0].startswith(version + "-")
    ):
        raise ValueError(
            f"Expected only the pinned toolchain {version}, got {toolchains}"
        )
    active = subprocess.check_output(["rustc", "--version"], text=True).split()
    if len(active) < 2 or active[:2] != ["rustc", version]:
        raise ValueError(f"Unexpected active compiler: {active}")
    print("Isolated toolchain:", toolchains[0], flush=True)


def main() -> None:
    """Execute the selected command using the repository build configuration."""
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["configure", "verify"])
    args = parser.parse_args()
    if args.action == "configure":
        configure(os.environ)
    else:
        verify(os.environ)


if __name__ == "__main__":
    main()
