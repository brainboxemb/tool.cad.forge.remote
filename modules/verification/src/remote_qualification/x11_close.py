"""Send the standard window-manager close event to a real X11 window (no WM required)."""

import ctypes as c
import ctypes.util


def request_close(window_id: int | str) -> None:
    """Request closure of the specified native X11 window."""
    x11 = c.CDLL(ctypes.util.find_library("X11") or "libX11.so.6")

    class Data(c.Union):
        _fields_ = [("b", c.c_char * 20), ("s", c.c_short * 10), ("l", c.c_long * 5)]

    class ClientMessage(c.Structure):
        _fields_ = [
            ("type", c.c_int),
            ("serial", c.c_ulong),
            ("send_event", c.c_int),
            ("display", c.c_void_p),
            ("window", c.c_ulong),
            ("message_type", c.c_ulong),
            ("format", c.c_int),
            ("data", Data),
        ]

    class Event(c.Union):
        _fields_ = [("client", ClientMessage), ("pad", c.c_long * 24)]

    x11.XOpenDisplay.argtypes = [c.c_char_p]
    x11.XOpenDisplay.restype = c.c_void_p
    x11.XInternAtom.argtypes = [c.c_void_p, c.c_char_p, c.c_int]
    x11.XInternAtom.restype = c.c_ulong
    x11.XSendEvent.argtypes = [
        c.c_void_p,
        c.c_ulong,
        c.c_int,
        c.c_long,
        c.POINTER(Event),
    ]
    x11.XFlush.argtypes = [c.c_void_p]
    x11.XCloseDisplay.argtypes = [c.c_void_p]
    display = x11.XOpenDisplay(None)
    if not display:
        raise RuntimeError("No X11 display")
    try:
        window = int(window_id)
        event = Event()
        event.client.type = 33  # ClientMessage
        event.client.display = display
        event.client.window = window
        event.client.message_type = x11.XInternAtom(display, b"WM_PROTOCOLS", 0)
        event.client.format = 32
        event.client.data.l[0] = x11.XInternAtom(display, b"WM_DELETE_WINDOW", 0)
        if not x11.XSendEvent(display, window, 0, 0, c.byref(event)):
            raise RuntimeError("Could not send WM_DELETE_WINDOW")
        x11.XFlush(display)
    finally:
        x11.XCloseDisplay(display)
