"""Separate SDK dependency bootstrap and locked interoperability gate."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[4]
PROBE = ROOT / "experiments/mcp-sdk"
OUT = ROOT / "build"
TARGET = ROOT / ".cache/mcp-sdk-target"


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=("lock", "probe"))
    args = parser.parse_args()
    original = (ROOT / "Cargo.lock").read_bytes()
    OUT.mkdir(exist_ok=True)
    lock = PROBE / "Cargo.lock"
    try:
        if args.action == "lock":
            if lock.exists():
                raise RuntimeError("SDK lock already exists")
            lock.write_bytes(original)
            metadata(False)
            metadata(True)
            data = lock.read_bytes()
            (OUT / "mcp-sdk-Cargo.lock").write_bytes(data)
            print("SDK_LOCK_BASE64_BEGIN")
            text = base64.b64encode(data).decode("ascii")
            for start in range(0, len(text), 120):
                print(text[start:start+120])
            print("SDK_LOCK_BASE64_END")
            old = packages(original)
            new = packages(data)
            (OUT / "mcp-sdk-lock.json").write_text(json.dumps({
                "sha256":hashlib.sha256(data).hexdigest(),
                "added":sorted(new-old), "removed":sorted(old-new)}, indent=2))
        else:
            before = lock.read_bytes()
            metadata(True)
            subprocess.run(["cargo","build","--locked","--manifest-path",str(PROBE/"Cargo.toml")],
                env=dict(os.environ,CARGO_TARGET_DIR=str(TARGET)),check=True,timeout=900)
            if lock.read_bytes() != before:
                raise RuntimeError("SDK lock changed")
            subprocess.run([sys.executable,str(PROBE/"test_http.py"),
                str(TARGET/"debug/forge-mcp-sdk-probe"),str(OUT/"mcp-sdk-http.json")],check=True,timeout=180)
    finally:
        if (ROOT / "Cargo.lock").read_bytes() != original:
            raise RuntimeError("Production lock changed")


def metadata(locked: bool) -> None:
    command = ["cargo","metadata","--format-version","1","--manifest-path",str(PROBE/"Cargo.toml")]
    if locked:
        command.append("--locked")
    with (OUT/"mcp-sdk-metadata.json").open("w",encoding="utf-8") as stream:
        subprocess.run(command,stdout=stream,check=True,timeout=300)


def packages(data: bytes) -> set[tuple[str,str,str,str]]:
    return {(p["name"],p["version"],p.get("source","local"),p.get("checksum","local"))
            for p in tomllib.loads(data.decode("utf-8"))["package"]}


if __name__ == "__main__":
    main()
