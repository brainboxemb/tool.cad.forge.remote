"""Actual local OS input for the shared WASM editor acceptance fixture."""

import ctypes
import os
import subprocess
import time
from collections.abc import Callable
from ctypes import wintypes

from .assistant_native_window_windows import Desktop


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
                return (rect["x"] + rect["width"] / 2, rect["y"] + rect["height"] / 2)
            previous = current
        else:
            previous = None
        time.sleep(0.1)
    raise TimeoutError(f"Enabled control did not settle: {name}")


def wait_for_hover(
    rpc: Callable[..., dict],
    name: str,
    center: tuple[float, float],
    after_frame: int,
    timeout: float = 10,
) -> None:
    """Require the moved pointer to reach the intended enabled egui response."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        state = rpc("ui.state")
        matches = [
            c for c in state["controls"] if c["command"] == name and c["enabled"]
        ]
        if state["frame"] > after_frame and len(matches) == 1:
            control = matches[0]
            rect = control["rect"]
            actual = (
                rect["x"] + rect["width"] / 2,
                rect["y"] + rect["height"] / 2,
            )
            if actual == center and control.get("hovered") is True:
                return
        time.sleep(0.1)
    raise TimeoutError(f"Pointer did not reach stable enabled control: {name}")


def wait_for_button_down(
    rpc: Callable[..., dict], after_frame: int, timeout: float = 10
) -> None:
    """Require the editor to observe the physical press in a newer frame."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        state = rpc("ui.state")
        if state["frame"] > after_frame and state["pointer_down"] is True:
            return
        time.sleep(0.1)
    raise TimeoutError("Editor did not observe the primary mouse button down")


def press_and_release(
    button: Callable[[int], None], acknowledge: Callable[[], None]
) -> None:
    """Release the real button even when acknowledgement fails."""
    button(0x0002)
    try:
        acknowledge()
    finally:
        button(0x0004)


def focus_editor(pid: int) -> str | tuple[int, int]:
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
    rpc: Callable[..., dict],
    window: str | tuple[int, int],
    name: str,
    timeout: float = 10,
) -> None:
    """Perform exactly one physical click, never an execution RPC."""
    x, y = stable_center(rpc, name, timeout)
    if os.name == "nt":
        desktop = _WindowsInput()
        frame = rpc("ui.state")["frame"]
        pressed_after = frame

        def hover():
            nonlocal pressed_after
            wait_for_hover(rpc, name, (x, y), frame, timeout)
            state = rpc("ui.state")
            assert not state["pointer_down"], "Primary mouse button already held"
            pressed_after = state["frame"]

        desktop.click(
            window,
            x,
            y,
            before_press=hover,
            after_press=lambda: wait_for_button_down(rpc, pressed_after, timeout),
        )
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


class _WindowsInput(Desktop):
    def __init__(self) -> None:
        super().__init__()
        self.bind("IsIconic", [wintypes.HWND], wintypes.BOOL)
        self.bind("ShowWindow", [wintypes.HWND, ctypes.c_int], wintypes.BOOL)
        self.bind("SetForegroundWindow", [wintypes.HWND], wintypes.BOOL)
        self.bind("GetForegroundWindow", [], wintypes.HWND)
        self.bind("GetDpiForWindow", [wintypes.HWND], wintypes.UINT)
        self.bind("SetThreadDpiAwarenessContext", [ctypes.c_void_p], ctypes.c_void_p)
        self.bind(
            "GetClientRect",
            [wintypes.HWND, ctypes.POINTER(wintypes.RECT)],
            wintypes.BOOL,
        )
        self.bind(
            "ClientToScreen",
            [wintypes.HWND, ctypes.POINTER(wintypes.POINT)],
            wintypes.BOOL,
        )
        self.bind("WindowFromPoint", [wintypes.POINT], wintypes.HWND)
        self.bind("GetAncestor", [wintypes.HWND, wintypes.UINT], wintypes.HWND)
        self.bind("SetCursorPos", [ctypes.c_int, ctypes.c_int], wintypes.BOOL)
        self.bind("GetCursorPos", [ctypes.POINTER(wintypes.POINT)], wintypes.BOOL)
        self.bind(
            "mouse_event",
            [wintypes.DWORD] * 4 + [ctypes.c_size_t],
            None,
        )

    def focus(self, pid: int) -> tuple[int, int]:
        """Resolve the real visible top-level window and confirm foreground."""
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            matches = self.windows(pid, "Forge CAD Remote ", prefix=True)
            if len(matches) == 1:
                window = matches[0]
                self.require_owned(window, pid)
                if self.api.IsIconic(window):
                    self.api.ShowWindow(window, 9)  # SW_RESTORE
                if self.api.GetForegroundWindow() != window:
                    self.api.SetForegroundWindow(window)
                if self.api.GetForegroundWindow() == window:
                    return window, pid
            time.sleep(0.1)
        raise TimeoutError("Actual Windows editor did not become foreground")

    def click(
        self,
        target: tuple[int, int],
        x: float,
        y: float,
        *,
        before_press: Callable[[], None],
        after_press: Callable[[], None],
    ) -> None:
        """Map egui logical points to physical client pixels, with occlusion guard."""
        window, pid = target
        self.require_owned(window, pid)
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
                rect.left <= point.x < rect.right and rect.top <= point.y < rect.bottom
            ):
                raise RuntimeError("Editor target is outside the visible client")
            if not self.api.ClientToScreen(window, ctypes.byref(point)):
                raise OSError("Cannot map editor target to screen")
            hit = self.api.WindowFromPoint(point)
            if self.api.GetAncestor(hit, 2) != window:  # GA_ROOT
                raise RuntimeError("Editor target is occluded")
            if not self.api.SetCursorPos(point.x, point.y):
                raise OSError("Cannot position actual mouse")
            before_press()
            self.require_owned(window, pid)
            if self.api.GetForegroundWindow() != window:
                raise RuntimeError("Editor lost focus before click")
            current = wintypes.POINT()
            if not self.api.GetCursorPos(ctypes.byref(current)):
                raise OSError("Cannot confirm actual mouse position")
            if (current.x, current.y) != (point.x, point.y):
                raise RuntimeError("Editor pointer moved before click")
            if self.api.GetAncestor(self.api.WindowFromPoint(current), 2) != window:
                raise RuntimeError("Editor target became occluded")
            press_and_release(
                lambda flag: self.api.mouse_event(flag, 0, 0, 0, 0),
                after_press,
            )
        finally:
            self.api.SetThreadDpiAwarenessContext(previous)
