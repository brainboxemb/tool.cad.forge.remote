"""Download the exact SolidCraft 0.53 host used in plugin qualification."""
import hashlib
from pathlib import Path
import platform
import tarfile
import urllib.request
import zipfile

BASE = "https://github.com/tangency-labs/solidcraft/releases/download/v0.53.0/"
HOSTS = {
    "Linux": ("solidcraft-0.53.0-linux-x86_64.tar.gz",
              "796a5783e4b9875175e9ae690b2ea4605a04f9cfb260b5f3b0ec34aa82fc73d5"),
    "Windows": ("solidcraft-0.53.0-windows-x64-portable.zip",
                "b99bf2cef63e0e470a744bfe297e3b4ef3279ea6df1148838f4739b295841d27"),
    "Darwin": ("solidcraft-cli-0.53.0-macos-universal.zip",
               "8d3fa145a293f96ba8fd6a7220b97d41a1924cb4bea50bf5465f94409a67ab5d"),
}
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
    name, sha256 = HOSTS[platform.system()]
    ROOT.mkdir(exist_ok=True)
    archive = ROOT / name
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
