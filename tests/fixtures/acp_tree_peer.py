"""Fixed Linux-only process-group fixture. No agent, network or CAD."""
import json
import os
import signal
import subprocess
import sys
import time


def main():
    scenario = sys.argv[1]
    if scenario == "ignore-term":
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
    helper = subprocess.Popen([sys.executable, "-u", "-c",
        "import signal,time; signal.signal(signal.SIGTERM,signal.SIG_IGN); time.sleep(60)"])
    print(json.dumps({"helper": helper.pid, "group": os.getpgrp()}), flush=True)
    if scenario == "leader-exits":
        # Exit without waiting for helper. The host retains the unreaped group leader.
        os._exit(0)
    # On a normal exit, the helper is deliberately still alive to test host cleanup.
    sys.stdin.read()
    if scenario == "ignore-term":
        time.sleep(60)


if __name__ == "__main__":
    main()
