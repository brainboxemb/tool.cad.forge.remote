"""Actual local OS input for the shared WASM editor acceptance fixture."""

import ctypes
import math
import os
import subprocess
import time
from collections.abc import Callable
from ctypes import wintypes

from .assistant_native_window_windows import Desktop


def physical_point(x: float, y: float, scale: float) -> tuple[int, int]:
    """Convert egui logical points using the application's effective scale."""
    if not math.isfinite(scale) or scale <= 0:
        raise ValueError("Invalid editor pixels-per-point")
    return round(x * scale), round(y * scale)


def contains_point(rect: wintypes.RECT, point: wintypes.POINT) -> bool:
    """Check a native half-open rectangle in its own coordinate space."""
    return rect.left <= point.x < rect.right and rect.top <= point.y < rect.bottom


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
    *,
    native: bool = False,
) -> None:
    """Require the moved pointer to reach the intended enabled egui response."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        state = rpc("ui.state")
        matches = [
            c
            for c in state["controls"]
            if c["command"] == name
            and c["enabled"]
            and (c.get("viewport") == "assistant-native") == native
        ]
        if state["frame"] > after_frame and len(matches) == 1:
            control = matches[0]
            if type(control.get("hovered")) is not bool:
                raise AssertionError(f"Missing boolean hover observation: {name}")
            rect = control["rect"]
            actual = (
                rect["x"] + rect["width"] / 2,
                rect["y"] + rect["height"] / 2,
            )
            if actual == center and control.get("hovered") is True:
                return
        time.sleep(0.1)
    raise TimeoutError(f"Pointer did not reach stable enabled control: {name}")


def input_observation(state: dict, native: bool) -> dict:
    """Read the input of the viewport that owns the actual control."""
    if not native:
        return state
    return state.get("assistant_native_input") or {}


def wait_for_button_down(
    rpc: Callable[..., dict],
    after_frame: int,
    timeout: float = 10,
    *,
    native: bool = False,
) -> None:
    """Require the target viewport to observe the physical press in a newer frame."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        state = rpc("ui.state")
        if (
            state["frame"] > after_frame
            and input_observation(state, native).get("pointer_down") is True
        ):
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
    *,
    native: bool = False,
) -> None:
    """Perform exactly one physical click, never an execution RPC."""
    x, y = stable_center(rpc, name, timeout)
    if os.name == "nt":
        if native:
            raise ValueError("Native Assistant viewport input is an X11 fixture")
        desktop = _WindowsInput()
        state = rpc("ui.state")
        frame = state["frame"]
        scale = state["pixels_per_point"]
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
            scale=scale,
            before_press=hover,
            after_press=lambda: wait_for_button_down(rpc, pressed_after, timeout),
        )
    else:
        click_x11(rpc, str(window), name, (x, y), timeout, native=native)


def click_x11(
    rpc: Callable[..., dict],
    window: str,
    name: str,
    center: tuple[float, float],
    timeout: float,
    *,
    native: bool = False,
) -> None:
    """Observe actual X11 hover and press in distinct frames before release."""
    state = rpc("ui.state")
    frame = state["frame"]
    scale = input_observation(state, native)["pixels_per_point"]
    x, y = physical_point(*center, scale)
    subprocess.run(
        ["xdotool", "mousemove", "--window", window, str(x), str(y)], check=True
    )
    wait_for_hover(rpc, name, center, frame, timeout, native=native)
    state = rpc("ui.state")
    observed = input_observation(state, native)
    assert observed["pointer_down"] is False, "Primary mouse button already held"
    assert observed["pixels_per_point"] == scale, "Editor scale changed before press"
    assert (
        subprocess.check_output(["xdotool", "getwindowfocus"], text=True).strip()
        == window
    ), "Editor lost X11 focus before click"
    pressed_after = state["frame"]

    def button(flag: int) -> None:
        action = "mousedown" if flag == 0x0002 else "mouseup"
        subprocess.run(["xdotool", action, "1"], check=True)

    press_and_release(
        button, lambda: wait_for_button_down(rpc, pressed_after, timeout, native=native)
    )


class _MonitorInfo(ctypes.Structure):
    _fields_ = [
        ("cbSize", wintypes.DWORD),
        ("rcMonitor", wintypes.RECT),
        ("rcWork", wintypes.RECT),
        ("dwFlags", wintypes.DWORD),
    ]


class _WindowsInput(Desktop):
    def __init__(self) -> None:
        super().__init__()
        self.bind("IsIconic", [wintypes.HWND], wintypes.BOOL)
        self.bind("IsZoomed", [wintypes.HWND], wintypes.BOOL)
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
        self.bind("MonitorFromPoint", [wintypes.POINT, wintypes.DWORD], wintypes.HANDLE)
        self.bind(
            "GetMonitorInfoW",
            [wintypes.HANDLE, ctypes.POINTER(_MonitorInfo)],
            wintypes.BOOL,
        )
        self.bind("GetClipCursor", [ctypes.POINTER(wintypes.RECT)], wintypes.BOOL)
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
                if not self.api.IsZoomed(window):
                    # The client capture can include pixels outside the work area.
                    self.api.ShowWindow(window, 3)  # SW_MAXIMIZE
                if self.api.GetForegroundWindow() != window:
                    self.api.SetForegroundWindow(window)
                if self.api.GetForegroundWindow() == window and self.api.IsZoomed(
                    window
                ):
                    return window, pid
            time.sleep(0.1)
        raise TimeoutError("Actual Windows editor did not become foreground")

    def click(
        self,
        target: tuple[int, int],
        x: float,
        y: float,
        *,
        scale: float,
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
            point = wintypes.POINT(*physical_point(x, y, scale))
            rect = wintypes.RECT()
            if not self.api.GetClientRect(window, ctypes.byref(rect)):
                raise OSError("Cannot read editor client rectangle")
            if not contains_point(rect, point):
                raise RuntimeError("Editor target is outside the visible client")
            if not self.api.ClientToScreen(window, ctypes.byref(point)):
                raise OSError("Cannot map editor target to screen")
            monitor = self.api.MonitorFromPoint(point, 0)  # MONITOR_DEFAULTTONULL
            info = _MonitorInfo()
            info.cbSize = ctypes.sizeof(info)
            if not monitor or not self.api.GetMonitorInfoW(monitor, ctypes.byref(info)):
                raise OSError("Cannot resolve editor target monitor")
            clip = wintypes.RECT()
            if not self.api.GetClipCursor(ctypes.byref(clip)):
                raise OSError("Cannot read OS cursor clipping rectangle")
            work = info.rcWork
            print(
                f"Windows input: logical=({x},{y}) scale={scale} dpi={dpi} "
                f"client=({rect.right},{rect.bottom}) screen=({point.x},{point.y}) "
                f"work=({work.left},{work.top},{work.right},{work.bottom}) "
                f"clip=({clip.left},{clip.top},{clip.right},{clip.bottom})",
                flush=True,
            )
            if not contains_point(work, point) or not contains_point(clip, point):
                raise RuntimeError("Editor target is outside accessible desktop area")
            hit = self.api.WindowFromPoint(point)
            if self.api.GetAncestor(hit, 2) != window:  # GA_ROOT
                raise RuntimeError("Editor target is occluded")
            if not self.api.SetCursorPos(point.x, point.y):
                raise OSError("Cannot position actual mouse")
            moved = wintypes.POINT()
            if not self.api.GetCursorPos(ctypes.byref(moved)):
                raise OSError("Cannot read actual mouse position after move")
            print(f"Windows pointer after move: ({moved.x},{moved.y})", flush=True)
            if (moved.x, moved.y) != (point.x, point.y):
                raise RuntimeError("OS clipped or moved the editor pointer")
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
