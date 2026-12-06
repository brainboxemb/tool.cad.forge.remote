"""Actual local OS input for the shared WASM editor acceptance fixture."""

import ctypes
import os
import subprocess
import time
from collections.abc import Callable
from ctypes import wintypes


def stable_center(
    rpc: Callable[..., dict], name: str, timeout: float = 10
) -> tuple[float, float]:
    """Find one enabled control with stable layout across distinct real frames."""
    deadline = time.monotonic() + timeout
    previous = None
    while time.monotonic() < deadline:
        state = rpc("ui.state")
        matches = [
            c["rect"]
            for c in state["controls"]
            if c["command"] == name and c["enabled"]
        ]
        if len(matches) == 1:
            rect = matches[0]
            current = (state["frame"], rect)
            if (
                previous is not None
                and current[0] > previous[0]
                and current[1] == previous[1]
            ):
                return (
                    rect["x"] + rect["width"] / 2,
                    rect["y"] + rect["height"] / 2,
                )
            previous = current
        else:
            previous = None
        time.sleep(0.1)
    raise TimeoutError(f"Enabled control did not settle: {name}")


def focus_editor(pid: int):
    """Focus the actual editor process, never an unrelated matching title."""
    if os.name == "nt":
        return _WindowsInput().focus(pid)
    window = subprocess.check_output(
        [
            "xdotool",
            "search",
            "--onlyvisible",
            "--pid",
            str(pid),
            "--name",
            "^Forge CAD Remote ",
        ],
        text=True,
    ).splitlines()[0]
    subprocess.run(
        ["xdotool", "windowraise", window, "windowfocus", window], check=True
    )
    return window


def click_control(
    rpc: Callable[..., dict], window, name: str, timeout: float = 10
) -> None:
    """Perform exactly one physical click, never an execution RPC."""
    x, y = stable_center(rpc, name, timeout)
    if os.name == "nt":
        _WindowsInput().click(window, x, y)
    else:
        subprocess.run(
            [
                "xdotool",
                "mousemove",
                "--window",
                str(window),
                str(int(x)),
                str(int(y)),
                "click",
                "1",
            ],
            check=True,
        )


class _WindowsInput:
    def __init__(self):
        self.api = ctypes.WinDLL("user32", use_last_error=True)
        self.callback = ctypes.WINFUNCTYPE(
            wintypes.BOOL, wintypes.HWND, wintypes.LPARAM
        )
        self._bind("EnumWindows", [self.callback, wintypes.LPARAM], wintypes.BOOL)
        self._bind("IsWindowVisible", [wintypes.HWND], wintypes.BOOL)
        self._bind("IsIconic", [wintypes.HWND], wintypes.BOOL)
        self._bind(
            "GetWindowThreadProcessId",
            [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)],
            wintypes.DWORD,
        )
        self._bind(
            "GetWindowTextW",
            [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int],
            ctypes.c_int,
        )
        self._bind("ShowWindow", [wintypes.HWND, ctypes.c_int], wintypes.BOOL)
        self._bind("SetForegroundWindow", [wintypes.HWND], wintypes.BOOL)
        self._bind("GetForegroundWindow", [], wintypes.HWND)
        self._bind("GetDpiForWindow", [wintypes.HWND], wintypes.UINT)
        self._bind(
            "SetThreadDpiAwarenessContext", [ctypes.c_void_p], ctypes.c_void_p
        )
        self._bind(
            "GetClientRect",
            [wintypes.HWND, ctypes.POINTER(wintypes.RECT)],
            wintypes.BOOL,
        )
        self._bind(
            "ClientToScreen",
            [wintypes.HWND, ctypes.POINTER(wintypes.POINT)],
            wintypes.BOOL,
        )
        self._bind("WindowFromPoint", [wintypes.POINT], wintypes.HWND)
        self._bind("GetAncestor", [wintypes.HWND, wintypes.UINT], wintypes.HWND)
        self._bind("SetCursorPos", [ctypes.c_int, ctypes.c_int], wintypes.BOOL)
        self._bind(
            "mouse_event",
            [wintypes.DWORD] * 4 + [ctypes.c_size_t],
            None,
        )

    def focus(self, pid: int) -> int:
        """Resolve the real visible top-level window and confirm foreground."""
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            matches = []

            @self.callback
            def collect(hwnd, _):
                owner = wintypes.DWORD()
                self.api.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
                if owner.value == pid and self.api.IsWindowVisible(hwnd):
                    title = ctypes.create_unicode_buffer(256)
                    self.api.GetWindowTextW(hwnd, title, len(title))
                    if title.value.startswith("Forge CAD Remote "):
                        matches.append(hwnd)
                return True

            if not self.api.EnumWindows(collect, 0):
                raise OSError("Could not enumerate Windows editor windows")
            if len(matches) == 1:
                window = matches[0]
                if self.api.IsIconic(window):
                    self.api.ShowWindow(window, 9)  # SW_RESTORE
                self.api.SetForegroundWindow(window)
                if self.api.GetForegroundWindow() == window:
                    return window
            time.sleep(0.1)
        raise TimeoutError("Actual Windows editor did not become foreground")

    def click(self, window: int, x: float, y: float) -> None:
        """Map egui logical points to physical client pixels, with occlusion guard."""
        previous = self.api.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4))
        if not previous:
            raise OSError("Cannot establish per-monitor-aware input coordinates")
        try:
            dpi = self.api.GetDpiForWindow(window)
            if not dpi or self.api.GetForegroundWindow() != window:
                raise RuntimeError("Editor is not the active DPI-aware window")
            point = wintypes.POINT(round(x * dpi / 96), round(y * dpi / 96))
            rect = wintypes.RECT()
            if not self.api.GetClientRect(window, ctypes.byref(rect)):
                raise OSError("Cannot read editor client rectangle")
            if not (
                rect.left <= point.x < rect.right
                and rect.top <= point.y < rect.bottom
            ):
                raise RuntimeError("Editor target is outside the visible client")
            if not self.api.ClientToScreen(window, ctypes.byref(point)):
                raise OSError("Cannot map editor target to screen")
            hit = self.api.WindowFromPoint(point)
            if self.api.GetAncestor(hit, 2) != window:  # GA_ROOT
                raise RuntimeError("Editor target is occluded")
            if not self.api.SetCursorPos(point.x, point.y):
                raise OSError("Cannot position actual mouse")
            if self.api.GetForegroundWindow() != window:
                raise RuntimeError("Editor lost focus before click")
            self.api.mouse_event(0x0002, 0, 0, 0, 0)  # LEFTDOWN
            self.api.mouse_event(0x0004, 0, 0, 0, 0)  # LEFTUP
        finally:
            self.api.SetThreadDpiAwarenessContext(previous)

    def _bind(self, name, args, result):
        function = getattr(self.api, name)
        function.argtypes = args
        function.restype = result
