"""Materialize the pinned Forge sources; verify exact Git blobs before freezing."""
import hashlib
import json
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path, PurePosixPath
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
PIN = json.loads((ROOT / "runtime/forge-sources.json").read_text(encoding="utf-8"))
DEST = ROOT / "src/python"


def plan():
    # Windows resolves nonexistent path components differently while another
    # thread creates those directories. Complete all directory creation first.
    DEST.mkdir(parents=True, exist_ok=True)
    root = DEST.resolve(strict=True)
    items = []
    for row in PIN["files"]:
        target = PurePosixPath(row["target"])
        if (target.is_absolute() or "\\" in row["target"] or ":" in row["target"]
                or not target.parts or ".." in target.parts):
            raise ValueError(f"Invalid source target: {target}")
        path = root.joinpath(*target.parts)
        path.parent.mkdir(parents=True, exist_ok=True)
        parent = path.parent.resolve(strict=True)
        if not parent.is_relative_to(root) or path.is_symlink():
            raise ValueError(f"Source target escapes frozen root: {target}")
        items.append((row, parent / path.name))
    return root, items


def fetch(item):
    row, path = item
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
    path.write_bytes(data)


def main():
    root, items = plan()
    with ThreadPoolExecutor(max_workers=8) as pool:
        list(pool.map(fetch, items))
    expected = {row["target"] for row in PIN["files"]}
    actual = {p.relative_to(root).as_posix() for p in root.rglob("*.py")}
    if expected != actual:
        raise ValueError("Unexpected frozen source files")
    print(f"Verified {len(expected)} Forge sources at {PIN['commit']}")


if __name__ == "__main__":
    main()
