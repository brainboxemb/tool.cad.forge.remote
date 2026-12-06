"""Standard SHA256SUMS for a complete portable directory, not authenticity."""

import hashlib
from pathlib import Path

NAME = "SHA256SUMS"


def digest(path: Path) -> str:
    """Hash a package file using SHA-256."""
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write(root: Path) -> Path:
    """Hash the complete package, then verify the exact file set and bytes."""
    output = root / NAME
    if output.exists() or output.is_symlink():
        raise ValueError("Checksum list already exists; start from a clean package")
    output.write_bytes(_contents(root))
    verify(root)
    return output


def verify(root: Path) -> None:
    """Reject missing, changed, extra or non-regular package entries."""
    checksum = root / NAME
    if checksum.is_symlink() or checksum.is_junction() or not checksum.is_file():
        raise ValueError("Missing or non-regular package checksum list")
    if checksum.read_bytes() != _contents(root):
        raise ValueError("Portable package differs from SHA256SUMS")


def _contents(root: Path) -> bytes:
    if root.is_symlink() or root.is_junction() or not root.is_dir():
        raise ValueError("Expected regular package directory")
    rows = []
    seen = set()
    for path in sorted(root.rglob("*"), key=lambda p: p.relative_to(root).as_posix()):
        relative = path.relative_to(root).as_posix()
        if (
            path.is_symlink()
            or path.is_junction()
            or "\\" in relative
            or any(ord(char) < 32 or ord(char) == 127 for char in relative)
        ):
            raise ValueError("Non-portable package entry")
        folded = relative.casefold()
        if folded in seen:
            raise ValueError("Ambiguous case-insensitive package entry")
        seen.add(folded)
        if relative == NAME:
            if not path.is_file():
                raise ValueError("Invalid checksum list")
            continue
        if folded == NAME.casefold():
            raise ValueError("Reserved checksum filename")
        if path.is_dir():
            continue
        if not path.is_file():
            raise ValueError("Non-regular package entry")
        rows.append(f"{digest(path)}  {relative}\n")
    if not rows:
        raise ValueError("Empty portable package")
    return "".join(rows).encode("utf-8")
