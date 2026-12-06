"""Render safe per-action timings in GitHub's job summary; never a qualification gate."""

import json
import math
import os
import re
from pathlib import Path


def read_json(path: Path) -> dict:
    """Read a JSON report, returning an empty mapping when it is unavailable."""
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
        return value if isinstance(value, dict) else {}
    except (OSError, ValueError):
        return {}


def label(value: object) -> str:
    """Normalize the displayed label for a CI action."""
    return (
        value
        if isinstance(value, str) and re.fullmatch(r"[a-zA-Z0-9._-]{1,80}", value)
        else "unknown"
    )


def duration(value: object) -> str:
    """Extract elapsed seconds from a recorded action."""
    if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
        return "—"
    seconds = float(value)
    return (
        f"{int(seconds // 60)}m {seconds % 60:04.1f}s"
        if seconds >= 60
        else f"{seconds:.1f}s"
    )


def count(value: object) -> str:
    """Extract the recorded test count."""
    return str(value) if type(value) is int and value >= 0 else "—"


def render(report: dict, setup: dict, native: dict, requested: str) -> str:
    """Render build, setup and native verification evidence as Markdown."""
    profile = label(report.get("profile", requested))
    platform = label(report.get("platform", setup.get("platform")))
    result = label(report.get("result", "not-recorded"))
    lines = [
        f"## CI timing · {profile} · {platform}",
        "",
        f"Build report: **{result}**. Timings are observations, not a qualification decision.",
        "",
        "| Action | Duration | Status |",
        "|---|---:|---|",
    ]
    if setup:
        lines.append(
            f"| Runner dependencies | {duration(setup.get('seconds'))} | {label(setup.get('result'))} |"
        )
    actions = report.get("actions", [])
    if not isinstance(actions, list):
        actions = []
    elapsed = 0.0
    known = 0
    for action in actions:
        if not isinstance(action, dict):
            continue
        seconds = action.get("seconds")
        lines.append(
            f"| `{label(action.get('name'))}` | {duration(seconds)} | {label(action.get('result'))} |"
        )
        if type(seconds) in (int, float) and math.isfinite(seconds) and seconds >= 0:
            elapsed += seconds
            known += 1
    if known:
        lines.append(f"| **Recorded build actions** | **{duration(elapsed)}** | |")
    if not actions:
        lines.append("| Build actions | — | not-recorded |")
    commands = report.get("commands", [])
    if isinstance(commands, list) and commands:
        lines += [
            "",
            "### Subprocess timings",
            "",
            "Included in action durations above; do not add these again.",
            "",
            "| Action / command | Duration | Status |",
            "|---|---:|---|",
        ]
        for command in commands:
            if isinstance(command, dict):
                lines.append(
                    f"| `{label(command.get('action'))} / {label(command.get('name'))}` | "
                    f"{duration(command.get('seconds'))} | {label(command.get('result'))} |"
                )
    if setup:
        lines += [
            "",
            f"Explicit Linux packages requested: {count(setup.get('requested_packages'))}; "
            f"missing before provisioning: {count(setup.get('missing_packages'))}. "
            "Transitive APT packages and network time vary by runner.",
        ]
    cases = native.get("cases")
    if isinstance(cases, dict) and cases:
        passed = sum(
            isinstance(row, dict) and row.get("result") == "passed"
            for row in cases.values()
        )
        lines += [
            "",
            "### Native geometry",
            "",
            f"- Cases passed: {passed}/{len(cases)}",
            f"- Workers: {count(native.get('workers'))}",
            f"- Case wall time: {duration(native.get('case_wall_seconds'))}",
            f"- Sum of case durations: {duration(native.get('case_sum_seconds'))}",
        ]
    lines += [
        "",
        "Full logs, build identity and qualification evidence remain in the job artifacts.",
        "",
    ]
    return "\n".join(lines)


def main() -> None:
    """Execute the selected command using the repository build configuration."""
    root = Path.cwd()
    report = read_json(root / "build/report.json")
    setup = read_json(root / "build/runner-setup.json")
    native = read_json(root / "native-headless-evidence.json")
    content = render(report, setup, native, os.environ.get("BUILD_PROFILE", "unknown"))
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if path:
        with Path(path).open("a", encoding="utf-8") as output:
            output.write(content)
    else:
        print(content)


if __name__ == "__main__":
    main()
