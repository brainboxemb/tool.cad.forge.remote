"""Repository-local entry point for the CI module (also usable outside GitHub)."""
import os
from pathlib import Path
import sys

MODULES = Path(__file__).resolve().parent / "src"
sys.path.insert(0, str(MODULES))
os.environ["PYTHONPATH"] = str(MODULES) + (os.pathsep + os.environ["PYTHONPATH"] if os.environ.get("PYTHONPATH") else "")

from buildctl.__main__ import main  # noqa: E402

if __name__ == "__main__":
    raise SystemExit(main())
