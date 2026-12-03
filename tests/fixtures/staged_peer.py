"""Fixed direct-child transport peer. Never spawns descendants or launches CAD."""
import sys
import time

scenario = sys.argv[1]
if scenario == "early-oversize":
    sys.stdout.buffer.write(b"x" * 33)
    sys.stdout.buffer.flush()
    time.sleep(20)
    sys.exit(0)

if scenario == "blocked-stdin":
    time.sleep(20)
    sys.exit(0)

for raw in sys.stdin.buffer:
    if scenario == "success":
        sys.stdout.buffer.write(b"reply:" + raw)
        sys.stdout.buffer.flush()
        continue
    if scenario == "delayed":
        time.sleep(20)
    elif scenario == "oversize":
        sys.stdout.buffer.write(b"x" * 33)
        sys.stdout.buffer.flush()
        time.sleep(20)
    elif scenario == "truncated":
        sys.stdout.buffer.write(b"partial")
        sys.stdout.buffer.flush()
    elif scenario == "utf8":
        sys.stdout.buffer.write(b"\xff\n")
        sys.stdout.buffer.flush()
    elif scenario == "total":
        sys.stdout.buffer.write(b"x" * 17)
        sys.stdout.buffer.flush()
        time.sleep(20)
    elif scenario == "stderr":
        sys.stderr.buffer.write(b"x" * 65536)
        sys.stderr.buffer.flush()
        time.sleep(20)
    elif scenario == "duplicate":
        sys.stdout.buffer.write(b"reply\nreply\n")
        sys.stdout.buffer.flush()
        # Wait for the owner's clean input close.
        sys.stdin.buffer.read()
    elif scenario != "exit":
        raise AssertionError(scenario)
    break
