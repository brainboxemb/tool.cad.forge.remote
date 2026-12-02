"""Download the exact SolidCraft 0.53 host used in plugin qualification."""
import hashlib
from pathlib import Path
import platform
import tarfile
import urllib.request
import zipfile

from buildctl.plan import load_config

CONFIG = load_config(Path(__file__).resolve().parents[1] / "build.yml")["toolchain"]
BASE = f"https://github.com/tangency-labs/solidcraft/releases/download/v{CONFIG['solidcraft']}/"
SYSTEM = {"Linux": "linux", "Windows": "windows", "Darwin": "macos"}
ROOT = Path(".host")


def executable(root, name):
    suffix = ".exe" if platform.system() == "Windows" else ""
    matches = [p for p in root.rglob(name + suffix) if p.is_file()]
    if len(matches) != 1:
        raise RuntimeError(f"Expected one {name} executable: {matches}")
    path = matches[0]
    if platform.system() != "Windows":
        path.chmod(0o755)
    return path.resolve()


def main():
    asset = CONFIG["host"][SYSTEM[platform.system()]]
    name, sha256 = asset["name"], asset["sha256"]
    ROOT.mkdir(exist_ok=True)
    archive = ROOT / name
    if not archive.exists():
        urllib.request.urlretrieve(BASE + name, archive)
    with archive.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != sha256:
            raise ValueError("SolidCraft host archive checksum mismatch")
    if name.endswith(".tar.gz"):
        with tarfile.open(archive, "r:gz") as bundle:
            bundle.extractall(ROOT, filter="data")
    else:
        with zipfile.ZipFile(archive) as bundle:
            bundle.extractall(ROOT)
    print(executable(ROOT, "solidcraft-cli"))
    if platform.system() == "Linux":
        print(executable(ROOT, "solidcraft"))


if __name__ == "__main__":
    main()
