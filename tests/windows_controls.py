"""Real native input to a verified PID-owned Windows editor window."""
import ctypes as c
from ctypes import wintypes as w
import time

from assistant_native_window_windows import Desktop, wait_for
from ui_controls import stable_control, control_center


class MouseInput(c.Structure):
    _fields_ = [("dx", w.LONG), ("dy", w.LONG), ("mouseData", w.DWORD),
                ("dwFlags", w.DWORD), ("time", w.DWORD), ("dwExtraInfo", c.c_size_t)]


class InputValue(c.Union):
    _fields_ = [("mi", MouseInput)]


class Input(c.Structure):
    _anonymous_ = ("value",)
    _fields_ = [("type", w.DWORD), ("value", InputValue)]


class WindowsControls(Desktop):
    def __init__(self, process):
        super().__init__()
        self.process = process
        self.pid = process.pid
        self.bind("GetForegroundWindow", [], w.HWND)
        self.bind("SetForegroundWindow", [w.HWND], w.BOOL)
        self.bind("IsIconic", [w.HWND], w.BOOL)
        self.bind("ShowWindow", [w.HWND, c.c_int], w.BOOL)
        self.bind("GetClientRect", [w.HWND, c.POINTER(w.RECT)], w.BOOL)
        self.bind("ClientToScreen", [w.HWND, c.POINTER(w.POINT)], w.BOOL)
        self.bind("WindowFromPoint", [w.POINT], w.HWND)
        self.bind("GetAncestor", [w.HWND, w.UINT], w.HWND)
        self.bind("SetCursorPos", [c.c_int, c.c_int], w.BOOL)
        self.bind("SendInput", [w.UINT, c.POINTER(Input), c.c_int], w.UINT)

    def focus(self):
        handles = wait_for(lambda: self.windows(self.pid, "Forge CAD Remote", prefix=True),
                           self.process)
        if len(handles) != 1:
            raise RuntimeError("Expected exactly one owned editor root")
        handle = handles[0]
        self.require_owned(handle, self.pid)
        if self.api.IsIconic(handle):
            self.api.ShowWindow(handle, 9)  # SW_RESTORE
        if self.api.GetForegroundWindow() != handle:
            self.api.SetForegroundWindow(handle)
            wait_for(lambda: self.api.GetForegroundWindow() == handle, self.process, timeout=5)
        return handle

    def click(self, rpc, name, timeout=20):
        handle = self.focus()
        rect, scale = stable_control(rpc, name, timeout)
        x, y = control_center(rect, scale)
        self.require_owned(handle, self.pid)
        bounds = w.RECT()
        if not self.api.GetClientRect(handle, c.byref(bounds)):
            raise c.WinError(c.get_last_error())
        if not (bounds.left <= x < bounds.right and bounds.top <= y < bounds.bottom):
            raise RuntimeError("Rendered target outside owned client area")
        point = w.POINT(x, y)
        if not self.api.ClientToScreen(handle, c.byref(point)):
            raise c.WinError(c.get_last_error())
        self._check_target(handle, point)
        if not self.api.SetCursorPos(point.x, point.y):
            raise c.WinError(c.get_last_error())
        self._check_target(handle, point)
        # One real down/up pair, never a semantic RPC or repeated click.
        events = (Input * 2)()
        events[0].mi.dwFlags = 0x0002  # MOUSEEVENTF_LEFTDOWN
        events[1].mi.dwFlags = 0x0004  # MOUSEEVENTF_LEFTUP
        if self.api.SendInput(2, events, c.sizeof(Input)) != 2:
            raise RuntimeError("Native click was not delivered")

    def _check_target(self, handle, point):
        self.require_owned(handle, self.pid)
        hit = self.api.WindowFromPoint(point)
        if (self.api.GetForegroundWindow() != handle or not hit
                or self.api.GetAncestor(hit, 2) != handle):
            raise RuntimeError("Target is not the foreground owned editor")
