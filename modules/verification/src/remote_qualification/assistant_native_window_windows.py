"""Exercise real, PID-owned Windows viewports without launching an agent."""

import ctypes as c
import json
import subprocess
import sys
import time
from collections.abc import Callable
from ctypes import wintypes as w
from pathlib import Path
from typing import TypeVar

WM_CLOSE = 0x0010


T = TypeVar("T")


class Desktop:
    """Access the Windows desktop through process-owned native handles."""

    def __init__(self) -> None:
        """Bind the required Win32 window functions."""
        self.api = c.WinDLL("user32", use_last_error=True)
        self.callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        self.bind("EnumWindows", [self.callback, w.LPARAM], w.BOOL)
        self.bind("IsWindowVisible", [w.HWND], w.BOOL)
        self.bind("GetWindowThreadProcessId", [w.HWND, c.POINTER(w.DWORD)], w.DWORD)
        self.bind("GetWindowTextW", [w.HWND, w.LPWSTR, c.c_int], c.c_int)
        self.bind("GetWindowRect", [w.HWND, c.POINTER(w.RECT)], w.BOOL)
        self.bind(
            "MoveWindow", [w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.BOOL], w.BOOL
        )
        self.bind("PostMessageW", [w.HWND, w.UINT, w.WPARAM, w.LPARAM], w.BOOL)
        # Compare screen coordinates using one DPI context for every operation.
        dpi = self.api.SetProcessDpiAwarenessContext
        dpi.argtypes = [c.c_void_p]
        dpi.restype = w.BOOL
        dpi(c.c_void_p(-4))

    def bind(self, name: str, args: list, result: type) -> None:
        """Bind a Win32 function with the specified argument and result types."""
        method = getattr(self.api, name)
        method.argtypes = args
        method.restype = result

    def owned(self, handle: int, pid: int) -> bool:
        """Check whether the native window belongs to the expected process."""
        owner = w.DWORD()
        return (
            bool(self.api.GetWindowThreadProcessId(handle, c.byref(owner)))
            and owner.value == pid
        )

    def windows(self, pid: int, title: str, prefix: bool = False) -> list[int]:
        """Enumerate process-owned windows matching the requested title."""
        found = []

        @self.callback
        def visit(handle, _):
            if self.owned(handle, pid) and self.api.IsWindowVisible(handle):
                name = c.create_unicode_buffer(256)
                self.api.GetWindowTextW(handle, name, len(name))
                if name.value.startswith(title) if prefix else name.value == title:
                    found.append(handle)
            return True

        if not self.api.EnumWindows(visit, 0):
            raise c.WinError(c.get_last_error())
        return found

    def require_owned(self, handle: int, pid: int) -> None:
        """Reject a handle not owned by the qualified process."""
        if not self.owned(handle, pid):
            raise RuntimeError("Window no longer belongs to the test process")

    def geometry(self, handle: int, pid: int) -> dict[str, int]:
        """Read the geometry of the process-owned native window."""
        self.require_owned(handle, pid)
        rect = w.RECT()
        if not self.api.GetWindowRect(handle, c.byref(rect)):
            raise c.WinError(c.get_last_error())
        return {
            "x": rect.left,
            "y": rect.top,
            "width": rect.right - rect.left,
            "height": rect.bottom - rect.top,
        }

    def move(
        self, handle: int, pid: int, x: int, y: int, width: int, height: int
    ) -> None:
        """Move and resize the process-owned native window."""
        self.require_owned(handle, pid)
        if not self.api.MoveWindow(handle, x, y, width, height, True):
            raise c.WinError(c.get_last_error())

    def close(self, handle: int, pid: int) -> None:
        """Request closure of the process-owned native window."""
        self.require_owned(handle, pid)
        if not self.api.PostMessageW(handle, WM_CLOSE, 0, 0):
            raise c.WinError(c.get_last_error())


def wait_for(
    predicate: Callable[[], T], process: subprocess.Popen, timeout: float = 40
) -> T:
    """Wait for the expected native window condition."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"Remote exited early: {process.returncode}")
        value = predicate()
        if value:
            return value
        time.sleep(0.1)
    raise RuntimeError("Timed out waiting for Windows native window state")


def main() -> None:
    """Qualify Assistant window movement and closure on Windows."""
    if sys.platform != "win32":
        raise RuntimeError("Windows native viewport test requires Windows")
    desktop = Desktop()
    process = subprocess.Popen([str(Path(sys.argv[1]).resolve()), "--assistant-window"])
    pid = process.pid
    try:
        roots = wait_for(
            lambda: desktop.windows(pid, "Forge CAD Remote", prefix=True), process
        )
        assistants = wait_for(
            lambda: desktop.windows(pid, "ForgeScript Assistant"), process
        )
        assert len(roots) == len(assistants) == 1
        root, assistant = roots[0], assistants[0]
        assert root != assistant
        document_before = desktop.geometry(root, pid)
        before = desktop.geometry(assistant, pid)
        x = 35 if before["x"] != 35 else 65
        y = 45 if before["y"] != 45 else 75
        width, height = before["width"] + 60, before["height"] + 40
        desktop.move(assistant, pid, x, y, width, height)

        def changed():
            current = desktop.geometry(assistant, pid)
            return (
                current
                if (
                    current["width"] == width
                    and current["height"] == height
                    and (current["x"], current["y"]) != (before["x"], before["y"])
                )
                else None
            )

        after = wait_for(changed, process)
        assert desktop.geometry(root, pid) == document_before, (
            "Assistant changed document geometry"
        )
        desktop.close(assistant, pid)
        wait_for(lambda: not desktop.windows(pid, "ForgeScript Assistant"), process)
        assert root in desktop.windows(pid, "Forge CAD Remote", prefix=True)
        assert desktop.geometry(root, pid) == document_before
        desktop.close(root, pid)
        assert process.wait(timeout=30) == 0
        output = Path("build/assistant-native-window-windows.json")
        output.parent.mkdir(exist_ok=True)
        evidence = {
            "result": "passed",
            "distinct_os_windows": True,
            "document_unchanged": True,
            "assistant_before": before,
            "assistant_after": after,
            "assistant_close_preserved_document": True,
            "document_close_exit": 0,
        }
        output.write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
        print(
            "Windows native Assistant window verified:",
            json.dumps(evidence),
            flush=True,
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
