"""Shared rendered-frame stability check; no semantic command activation."""
import math
import time


def stable_control(rpc, name, timeout=10):
    deadline = time.monotonic() + timeout
    previous = None
    while time.monotonic() < deadline:
        state = rpc("ui.state")
        matches = [c["rect"] for c in state["controls"]
                   if c["command"] == name and c["enabled"]]
        if len(matches) == 1:
            rect = matches[0]
            scale = state.get("pixels_per_point", 1.0)
            current = (state["frame"], rect, scale)
            if (previous is not None and current[0] > previous[0]
                    and current[1:] == previous[1:]):
                return rect, scale
            previous = current
        else:
            previous = None
        time.sleep(.1)
    raise TimeoutError(f"Enabled control did not settle: {name}")


def control_center(rect, scale):
    x, y, width, height = (rect[k] for k in ("x", "y", "width", "height"))
    if (not all(math.isfinite(v) for v in (x, y, width, height, scale))
            or not 0 < scale <= 8 or width <= 0 or height <= 0):
        raise ValueError("Invalid rendered control geometry")
    return int((x + width / 2) * scale), int((y + height / 2) * scale)
