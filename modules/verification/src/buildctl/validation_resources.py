"""Diagnostic, sampled RSS of the existing validation self-test process tree.

RSS counts shared pages in each process; samples can miss short-lived peaks.
This observation is not a resource limit or process-containment proof.
"""

import json
import subprocess
import sys
import time
from pathlib import Path

INTERVAL = 0.1
MAX_PROCESSES = 64
MAX_TASKS = 256


def sample_tree(pid: int, proc: Path = Path("/proc")) -> dict:
    """Read each process once, following children of every observed thread."""
    pending = [pid]
    seen = set()
    root = None
    descendant = 0
    descendants = 0
    complete = True
    tasks = 0
    while pending:
        current = pending.pop()
        if current in seen:
            continue
        if len(seen) >= MAX_PROCESSES:
            complete = False
            break
        seen.add(current)
        directory = proc / str(current)
        try:
            rss = next(
                line
                for line in (directory / "status").read_text().splitlines()
                if line.startswith("VmRSS:")
            ).split()
            if len(rss) != 3 or rss[2] != "kB" or int(rss[1]) < 0:
                raise ValueError("invalid VmRSS")
            amount = int(rss[1]) * 1024
            if current == pid:
                root = amount
            else:
                descendant += amount
                descendants += 1
        except (OSError, StopIteration, ValueError):
            complete = False
        try:
            for task in (directory / "task").iterdir():
                tasks += 1
                if tasks > MAX_TASKS:
                    complete = False
                    break
                try:
                    children = (task / "children").read_text().split()
                    for child in children:
                        number = int(child)
                        if number <= 0:
                            raise ValueError("invalid child PID")
                        if number not in seen and number not in pending:
                            if len(seen) + len(pending) >= MAX_PROCESSES:
                                complete = False
                                break
                            pending.append(number)
                except (OSError, ValueError):
                    complete = False
        except OSError:
            complete = False
    return {
        "root_rss_bytes": root,
        "descendant_rss_bytes": descendant,
        "descendants_observed": descendants,
        "complete": complete and root is not None,
    }


def summarize(samples: list[dict]) -> dict:
    """Summarize complete simultaneous process-tree samples and disclose partial observations."""
    usable = [sample for sample in samples if sample["complete"]]
    result = {
        "method": "linux-proc-sampled-rss",
        "interval_seconds": INTERVAL,
        "samples": len(samples),
        "complete_samples": len(usable),
        "partial_samples": len(samples) - len(usable),
        "status": (
            "unavailable"
            if not usable
            else "partial"
            if len(usable) != len(samples)
            else "sampled"
        ),
        "root_peak_rss_bytes": None,
        "descendant_peak_rss_bytes": None,
        "aggregate_peak_rss_bytes": None,
        "max_descendants_observed": None,
        "limitations": "Sampled RSS may miss peaks and double-count shared pages; not a containment proof.",
    }
    if usable:
        result.update(
            root_peak_rss_bytes=max(s["root_rss_bytes"] for s in usable),
            descendant_peak_rss_bytes=max(s["descendant_rss_bytes"] for s in usable),
            aggregate_peak_rss_bytes=max(
                s["root_rss_bytes"] + s["descendant_rss_bytes"] for s in usable
            ),
            max_descendants_observed=max(s["descendants_observed"] for s in usable),
        )
    return result


def run_self_test(binary: Path, cwd: Path | None = None) -> tuple[dict, float, dict]:
    """Run exactly the existing acceptance executable and sample while it runs."""
    command = [str(binary), "--validation-self-test"]
    start = time.monotonic()
    if sys.platform != "linux" or not Path("/proc/self/status").is_file():
        output = subprocess.check_output(
            command, cwd=cwd, encoding="utf-8", timeout=240
        )
        return (
            json.loads(output),
            round(time.monotonic() - start, 3),
            {"status": "unavailable", "reason": "Linux procfs sampling not available"},
        )
    samples = []
    deadline = start + 240
    with subprocess.Popen(
        command, cwd=cwd, stdout=subprocess.PIPE, encoding="utf-8"
    ) as process:
        try:
            while True:
                if process.poll() is None:
                    samples.append(sample_tree(process.pid))
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise subprocess.TimeoutExpired(command, 240)
                try:
                    output, _ = process.communicate(timeout=min(INTERVAL, remaining))
                    break
                except subprocess.TimeoutExpired:
                    continue
        except BaseException:
            process.kill()
            process.wait()
            raise
        if process.returncode:
            raise subprocess.CalledProcessError(
                process.returncode, command, output=output
            )
    return json.loads(output), round(time.monotonic() - start, 3), summarize(samples)
