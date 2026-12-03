"""Windows fixed process-tree fixture. No external service or CAD access."""
import ctypes
import os
from pathlib import Path
import subprocess
import sys
import time

scenario, marker = sys.argv[1:]
assert os.name == "nt"
assert not ctypes.windll.kernel32.GetConsoleWindow()
helper = subprocess.Popen(
    [sys.executable, "-c", "import time; time.sleep(120)"],
    stdin=sys.stdin, stdout=sys.stdout, stderr=sys.stderr,
    creationflags=subprocess.CREATE_NO_WINDOW,
)
Path(marker).write_text(str(helper.pid), encoding="utf-8")
if scenario == "leader-exits":
    sys.exit(0)
if scenario == "oversize":
    sys.stdout.write("x" * 65537 + "\n")
    sys.stdout.flush()
time.sleep(120)
