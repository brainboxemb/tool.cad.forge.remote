"""Download and verify the configured SolidCraft host, isolated by version."""

import hashlib
import platform
import tarfile
import urllib.request
import zipfile
from pathlib import Path

from .plan import load_config

CONFIG = load_config(Path(__file__).resolve().parents[4] / "build.yml")["toolchain"]
BASE = f"https://github.com/tangency-labs/solidcraft/releases/download/v{CONFIG['solidcraft']}/"
SYSTEM = {"Linux": "linux", "Windows": "windows", "Darwin": "macos"}
ROOT = Path(".host")


def main() -> None:
    """Download and verify the configured SolidCraft archive before exposing executables."""
    asset = CONFIG["host"][SYSTEM[platform.system()]]
    name, sha256 = asset["name"], asset["sha256"]
    ROOT.mkdir(exist_ok=True)
    archive = ROOT / name
    if not archive.exists():
        urllib.request.urlretrieve(BASE + name, archive)
    with archive.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != sha256:
            raise ValueError("SolidCraft host archive checksum mismatch")
    destination = ROOT / CONFIG["solidcraft"]
    destination.mkdir(exist_ok=True)
    if name.endswith(".tar.gz"):
        with tarfile.open(archive, "r:gz") as bundle:
            bundle.extractall(destination, filter="data")
    else:
        with zipfile.ZipFile(archive) as bundle:
            bundle.extractall(destination)
    print(executable(ROOT, "solidcraft-cli"))
    if platform.system() == "Linux":
        print(executable(ROOT, "solidcraft"))


def executable(root: Path, name: str) -> Path:
    """Resolve one executable in the exact configured SolidCraft version directory."""
    suffix = ".exe" if platform.system() == "Windows" else ""
    version_root = root / CONFIG["solidcraft"]
    matches = [p for p in version_root.rglob(name + suffix) if p.is_file()]
    if len(matches) != 1:
        raise RuntimeError(f"Expected one {name} executable: {matches}")
    path = matches[0]
    if platform.system() != "Windows":
        path.chmod(0o755)
    return path.resolve()


if __name__ == "__main__":
    main()
