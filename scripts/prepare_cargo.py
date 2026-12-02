"""Resolve RustPython 0.5's broad pymath dependency to the matching BigInt ABI.

Cargo is allowed to select a newer, incompatible malachite-bigint for pymath
(its dependency is "0"), despite RustPython 0.5 requiring the 0.9 series.
Keep the entire resolved graph on the verified compatible 0.9.2 release.
"""
import argparse
import subprocess
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PIN = "0.9.2"


def run(*args):
    subprocess.run(["cargo", *args], cwd=ROOT, check=True)


def versions():
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
    return {p["version"] for p in lock["package"] if p["name"] == "malachite-bigint"}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    if args.check:
        if versions() != {PIN}:
            raise RuntimeError(f'Unaligned RustPython BigInt dependencies: {versions()}')
        print(f'RustPython BigInt ABI: {PIN}')
        return
    if not (ROOT / "Cargo.lock").is_file():
        run("generate-lockfile")
    for version in sorted(versions() - {PIN}):
        run("update", "-p", f"malachite-bigint@{version}", "--precise", PIN)
    if versions() != {PIN}:
        raise RuntimeError(f"Unaligned RustPython BigInt dependencies: {versions()}")
    print(f"RustPython BigInt ABI: {PIN}")


if __name__ == "__main__":
    main()
