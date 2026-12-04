"""Click a real X11 control only after its layout settles across rendered frames."""
import subprocess
from ui_controls import stable_control


def click_control(rpc, window, name, timeout=10):
    """No semantic shortcut or repeated click: discover a stable enabled target."""
    rect, _ = stable_control(rpc, name, timeout)
    x = int(rect["x"] + rect["width"] / 2)
    y = int(rect["y"] + rect["height"] / 2)
    subprocess.run(["xdotool", "mousemove", "--window", window,
                    str(x), str(y), "click", "1"], check=True)
