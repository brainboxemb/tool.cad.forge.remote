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
    ready_read, ready_write = os.pipe()
    helper = subprocess.Popen([sys.executable, "-u", "-c",
        "import os,signal,sys,time; signal.signal(signal.SIGTERM,signal.SIG_IGN); "
        "os.write(int(sys.argv[1]), b'1'); os.close(int(sys.argv[1])); time.sleep(60)",
        str(ready_write)], pass_fds=(ready_write,))
    os.close(ready_write)
    assert os.read(ready_read, 1) == b"1"
    os.close(ready_read)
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
