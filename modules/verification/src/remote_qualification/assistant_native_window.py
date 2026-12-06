"""Prove the Assistant is an independently managed OS window, not an overlay."""

import json
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import TypeVar

from .x11_close import request_close

T = TypeVar("T")


def windows(pattern: str) -> list[str]:
    """Find native windows matching the specified title pattern."""
    result = subprocess.run(
        ["xdotool", "search", "--onlyvisible", "--name", pattern],
        text=True,
        capture_output=True,
        check=False,
    )
    if result.returncode not in (0, 1):
        raise RuntimeError(result.stderr)
    return result.stdout.split()


def geometry(window: str) -> dict[str, int]:
    """Read the current native window geometry."""
    result = subprocess.check_output(
        ["xdotool", "getwindowgeometry", "--shell", window],
        text=True,
    )
    return {
        key: int(value)
        for key, value in (
            line.split("=", 1) for line in result.splitlines() if "=" in line
        )
        if key in {"X", "Y", "WIDTH", "HEIGHT"}
    }


def wait_for(
    predicate: Callable[[], T], process: subprocess.Popen, timeout: float = 20
) -> T:
    """Wait for the requested native window condition within a bounded interval."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"Remote exited early: {process.returncode}")
        value = predicate()
        if value:
            return value
        time.sleep(0.1)
    raise RuntimeError("Timed out waiting for native window state")


def main() -> None:
    """Qualify the native Assistant window independently of the CAD document."""
    process = subprocess.Popen([str(Path(sys.argv[1]).resolve()), "--assistant-window"])
    try:
        root = wait_for(lambda: windows("^Forge CAD Remote"), process)[0]
        assistant = wait_for(lambda: windows("^ForgeScript Assistant$"), process)[0]
        assert root != assistant
        document_before = geometry(root)
        assistant_before = geometry(assistant)
        x = 35 if assistant_before["X"] != 35 else 65
        y = 45 if assistant_before["Y"] != 45 else 75
        subprocess.run(["xdotool", "windowmove", assistant, str(x), str(y)], check=True)
        subprocess.run(["xdotool", "windowsize", assistant, "510", "470"], check=True)

        def changed():
            current = geometry(assistant)
            return (
                current
                if (
                    current["WIDTH"] == 510
                    and current["HEIGHT"] == 470
                    and (current["X"], current["Y"])
                    != (assistant_before["X"], assistant_before["Y"])
                )
                else None
            )

        assistant_after = wait_for(changed, process)
        assert geometry(root) == document_before, (
            "Assistant move/resize changed the document"
        )
        request_close(assistant)
        wait_for(lambda: not windows("^ForgeScript Assistant$"), process)
        assert root in windows("^Forge CAD Remote")
        request_close(root)
        assert process.wait(timeout=20) == 0
        output = Path("build/assistant-native-window.json")
        output.parent.mkdir(exist_ok=True)
        output.write_text(
            json.dumps(
                {
                    "result": "passed",
                    "distinct_os_windows": True,
                    "document_unchanged": True,
                    "assistant_before": assistant_before,
                    "assistant_after": assistant_after,
                    "assistant_close_preserved_document": True,
                    "document_close_exit": 0,
                },
                indent=2,
            )
            + "\n",
            encoding="utf-8",
        )
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=5)


if __name__ == "__main__":
    main()
