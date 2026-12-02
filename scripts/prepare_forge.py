"""Materialize the pinned Forge sources; verify the exact Git blobs before freezing."""
import hashlib
import json
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
PIN = json.loads((ROOT / "runtime/forge-sources.json").read_text(encoding="utf-8"))
DEST = ROOT / "src/python"


def fetch(row):
    path = DEST / row["target"]
    if not path.resolve().is_relative_to(DEST.resolve()):
        raise ValueError(f"Invalid source path: {path.resolve()} not in {DEST.resolve()}")
    url = f"https://raw.githubusercontent.com/{PIN['repo']}/{PIN['commit']}/{row['path']}"
    data = path.read_bytes() if path.exists() else b""
    def valid(value):
        return len(value) == row["bytes"] and hashlib.sha1(
            f"blob {len(value)}\0".encode() + value
        ).hexdigest() == row["blob"]
    if not valid(data):
        with urllib.request.urlopen(url, timeout=60) as response:
            data = response.read(row["bytes"] + 1)
    if not valid(data):
        raise ValueError(f"Forge source mismatch: {url}")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)


def main():
    DEST.mkdir(parents=True, exist_ok=True)
    with ThreadPoolExecutor(max_workers=8) as pool:
        list(pool.map(fetch, PIN["files"]))
    expected = {row["target"] for row in PIN["files"]}
    actual = {p.relative_to(DEST).as_posix() for p in DEST.rglob("*.py")}
    if expected != actual:
        raise ValueError("Unexpected frozen source files")
    print(f"Verified {len(expected)} Forge sources at {PIN['commit']}")


if __name__ == "__main__":
    main()
