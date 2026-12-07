"""Bounded independent native case scheduling; all evidence is returned to the owner."""

import time
from collections.abc import Callable, Iterator
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path


def run_cases(
    root: Path, tasks: list[tuple[str, Callable[[Path], dict]]], jobs: int
) -> Iterator[tuple[str, dict]]:
    """Execute independent native cases within the configured bounded concurrency."""
    if type(jobs) is not int or not 1 <= jobs <= 4:
        raise ValueError("Native worker count must be between 1 and 4")
    names = [name for name, _ in tasks]
    if len(set(names)) != len(names):
        raise ValueError("Duplicate native case identity")
    if any(not name or not name.replace("_", "").isalnum() for name in names):
        raise ValueError("Invalid native case identity")

    def execute(name, operation):
        started = time.monotonic()
        try:
            workspace = root / name
            workspace.mkdir()
            result = operation(workspace)
            if not isinstance(result, dict) or result.get("result") not in {
                "passed",
                "failed",
            }:
                raise ValueError("Missing native case result")
        except Exception as error:
            result = {"result": "failed", "error": str(error)}
        return {**result, "seconds": round(time.monotonic() - started, 3)}

    with ThreadPoolExecutor(max_workers=jobs, thread_name_prefix="native-case") as pool:
        futures = {
            pool.submit(execute, name, operation): name for name, operation in tasks
        }
        for future in as_completed(futures):
            yield futures[future], future.result()
