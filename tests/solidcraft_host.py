"""Download the exact SolidCraft 0.53 Linux host used by plugin qualification."""
import hashlib
from pathlib import Path
import tarfile
import urllib.request

URL = "https://github.com/tangency-labs/solidcraft/releases/download/v0.53.0/solidcraft-0.53.0-linux-x86_64.tar.gz"
SHA256 = "796a5783e4b9875175e9ae690b2ea4605a04f9cfb260b5f3b0ec34aa82fc73d5"
ROOT = Path(".host")


def main():
    ROOT.mkdir(exist_ok=True)
    archive = ROOT / "solidcraft.tar.gz"
    urllib.request.urlretrieve(URL, archive)
    with archive.open("rb") as stream:
        assert hashlib.file_digest(stream, "sha256").hexdigest() == SHA256
    with tarfile.open(archive, "r:gz") as bundle:
        bundle.extractall(ROOT, filter="data")
    for name in ("solidcraft", "solidcraft-cli"):
        matches = [p for p in ROOT.rglob(name) if p.is_file()]
        assert len(matches) == 1, (name, matches)
        matches[0].chmod(0o755)
        print(matches[0].resolve())


if __name__ == "__main__":
    main()
