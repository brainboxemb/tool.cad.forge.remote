"""Click a real X11 control only after its layout settles across rendered frames."""

import subprocess
import time
from collections.abc import Callable


def click_control(
    rpc: Callable[..., dict], window: str, name: str, timeout: float = 10
) -> None:
    """No semantic shortcut or repeated click: discover a stable enabled target."""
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
                x = int(rect["x"] + rect["width"] / 2)
                y = int(rect["y"] + rect["height"] / 2)
                subprocess.run(
                    [
                        "xdotool",
                        "mousemove",
                        "--window",
                        window,
                        str(x),
                        str(y),
                        "click",
                        "1",
                    ],
                    check=True,
                )
                return
            previous = current
        else:
            previous = None
        time.sleep(0.1)
    raise TimeoutError(f"Enabled control did not settle: {name}")
