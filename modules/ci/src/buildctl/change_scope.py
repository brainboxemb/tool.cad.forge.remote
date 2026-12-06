"""Conservative narrative-only selection; never substitute for binary qualification."""

import re
import subprocess
from pathlib import Path

# Deliberately exclude packaged manuals, CHANGELOG, licenses, release policy,
# preview instructions, generated references, build and machine-readable inputs.
NARRATIVE = frozenset(
    {
        "README.md",
        "AGENTS.md",
        "docs/design.md",
        "docs/plan.md",
        "docs/handoff.md",
        "docs/log.md",
        "docs/change-index.md",
        "docs/rust_standard.md",
    }
)
CHANGE = re.compile(r"docs/changes/[0-9]{4}-[a-z0-9][a-z0-9-]*\.md\Z")
SHA = re.compile(r"[0-9a-f]{40}\Z")


def is_narrative_only(root: Path, base: str) -> bool:
    """Require the exact event base as first parent of the checked-out tree.

    Shallow/missing/stale/forced/multi-commit history, empty diff, deletion,
    rename and unusual modes fall back to the normal build. No pathspec filter
    is applied to Git: every changed entry must be independently admitted.
    """
    if not SHA.fullmatch(base) or base == "0" * 40:
        return False
    try:
        first_parent = subprocess.check_output(
            ["git", "rev-parse", "HEAD^1"],
            cwd=root,
            stderr=subprocess.DEVNULL,
            text=True,
            timeout=10,
        ).strip()
        if first_parent != base:
            return False
        raw = subprocess.check_output(
            ["git", "diff", "--raw", "-z", "--no-renames", base, "HEAD", "--"],
            cwd=root,
            stderr=subprocess.DEVNULL,
            timeout=10,
        )
        return _narrative_diff(raw)
    except (OSError, ValueError, UnicodeError, subprocess.SubprocessError):
        return False


def select_profile(
    config: dict,
    normal: str,
    requested: str,
    target: str,
    actions: list[str] | None,
    root: Path,
    base: str,
) -> str:
    """Only automatic selection may choose the existing Python-only plan."""
    if (
        requested
        or target
        or actions
        or normal
        not in {
            config["default_profile"],
            config["extended_profile"],
        }
    ):
        return normal
    if is_narrative_only(root, base):
        return "plan"
    return normal


def _narrative_diff(raw: bytes) -> bool:
    if not raw or not raw.endswith(b"\0"):
        return False
    entries = raw[:-1].split(b"\0")
    if len(entries) % 2:
        return False
    for header, path in zip(entries[::2], entries[1::2]):
        # A regular non-executable Markdown addition or modification only.
        fields = header.split()
        if len(fields) != 5 or fields[1] != b"100644":
            return False
        if (fields[0], fields[4]) not in {
            (b":100644", b"M"),
            (b":000000", b"A"),
        }:
            return False
        try:
            name = path.decode("utf-8", errors="strict")
        except UnicodeError:
            return False
        if name not in NARRATIVE and not CHANGE.fullmatch(name):
            return False
    return True
