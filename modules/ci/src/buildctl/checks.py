"""Run independently owned infrastructure unit tests and tooling style checks."""

import argparse
import subprocess
import sys
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[4]


def test_directories(root: Path) -> list[Path]:
    """Resolve each declared Python module and its independent test suite."""
    directories = []
    for module in sorted((root / "modules").iterdir()):
        if not module.is_dir():
            continue
        config = yaml.safe_load((module / "ci.yml").read_text(encoding="utf-8"))
        if (
            config["schema"] != 1
            or config["id"] != module.name
            or config["kind"] != "python"
        ):
            raise ValueError(f"Invalid module declaration: {module}")
        directory = module / "tests"
        if not (module / "pyproject.toml").is_file() or not (module / "src").is_dir():
            raise ValueError(f"Incomplete module: {module}")
        if not any(directory.glob("test_*.py")):
            raise ValueError(f"Missing module tests: {module}")
        directories.append(directory)
    return directories


def main() -> None:
    """Run all tests, a single owning module, or the repository style gate."""
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--module")
    mode.add_argument("--style", action="store_true")
    args = parser.parse_args()
    if args.style:
        check_style(ROOT)
        return
    directories = test_directories(ROOT)
    if args.module:
        directories = [
            path
            for path in directories
            if path.parent.name == args.module
            and path.parent.parent == ROOT / "modules"
        ]
        if not directories:
            parser.error(f"Unknown Python module: {args.module}")
    for directory in directories:
        print(
            f"=== Python tests: {directory.relative_to(ROOT).as_posix()} ===",
            flush=True,
        )
        subprocess.run(
            [
                sys.executable,
                "-m",
                "unittest",
                "discover",
                "-s",
                str(directory),
                "-p",
                "test_*.py",
            ],
            cwd=ROOT,
            check=True,
        )


def check_style(root: Path) -> None:
    """Check maintained infrastructure only; never format frozen inputs."""
    for command in (["check", "modules"], ["format", "--check", "modules"]):
        subprocess.run([sys.executable, "-m", "ruff", *command], cwd=root, check=True)


if __name__ == "__main__":
    main()
