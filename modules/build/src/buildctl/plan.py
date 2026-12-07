"""Validate and resolve the action graph."""

import re
from collections.abc import Iterable
from pathlib import Path

from .configuration import read_config

ACTIONS = frozenset(
    "validate python-style release-inventory dependency-licenses prepare-runtime dependencies unit stub prepare-forge prepare-validation validation-acceptance validation-comparison prepare-linked-validation linked-validation-acceptance runtime worker-build host staging-host-observe staging-host-adapter wasm-cad-lock wasm-cad-test wasm-cad-private-test wasm-cad-windows-editor-test prepare-wasm-preview native-test ui-build ui-test desktop-build desktop-native desktop-e2e package-preview mcp-dependency-refresh mcp-ui-build mcp-ui-test mcp-windows-test assistant-preview-linux assistant-preview-windows package-assistant-preview".split()
)
PLATFORMS = ("linux", "windows", "macos")


def load_config(path: Path | str) -> dict:
    """Validate the complete build graph, profiles, platforms and pinned host policy."""
    config = read_config(Path(path))
    if not isinstance(config, dict) or config.get("schema") != 1:
        raise ValueError("Unsupported build schema")
    actions = config["actions"]
    if set(actions) != ACTIONS:
        raise ValueError("Unknown or missing action")
    resolve(actions, actions)
    profiles = config["profiles"]
    if config["default_profile"] not in profiles:
        raise ValueError("Unknown default profile")
    for name, profile in profiles.items():
        selected = resolve(actions, profile["actions"])
        if "wasm-cad-private-test" in selected and (
            profile.get("gui")
            or any(
                a in selected
                for a in (
                    "desktop-build",
                    "mcp-ui-build",
                    "ui-build",
                    "wasm-cad-test",
                    "wasm-cad-windows-editor-test",
                    "package-preview",
                    "package-assistant-preview",
                )
            )
        ):
            raise ValueError(f"Private CAD profile must not build the editor: {name}")
        if "package-assistant-preview" in selected:
            gates = [
                a
                for a in ("assistant-preview-linux", "assistant-preview-windows")
                if a in selected
            ]
            if len(gates) != 1 or selected.index(gates[0]) > selected.index(
                "package-assistant-preview"
            ):
                raise ValueError(
                    f"Assistant packaging requires preceding platform gate: {name}"
                )
            if (
                "prepare-linked-validation" not in selected
                or "linked-validation-acceptance" not in selected
                or "desktop-build" not in selected
                or selected.index("linked-validation-acceptance")
                > selected.index("package-assistant-preview")
            ):
                raise ValueError(
                    f"Assistant packaging requires preceding linked validation: {name}"
                )
        if "validation-comparison" in selected and (
            name != "validation-comparison"
            or profile["platforms"] != ["linux"]
            or profile["actions"] != ["validation-comparison"]
            or profile.get("gui")
        ):
            raise ValueError(
                f"Comparison is an isolated Linux-only qualification: {name}"
            )
        if "prepare-wasm-preview" in selected:
            gates = [
                a
                for a in ("wasm-cad-test", "wasm-cad-windows-editor-test")
                if a in selected
            ]
            if (
                len(gates) != 1
                or "desktop-build" not in selected
                or "package-assistant-preview" not in selected
                or not (
                    selected.index("prepare-wasm-preview")
                    < selected.index("desktop-build")
                    < selected.index(gates[0])
                    < selected.index("package-assistant-preview")
                )
            ):
                raise ValueError(
                    f"Integrated preview requires exact editor gate: {name}"
                )
        elif "wasm-cad-windows-editor-test" in selected:
            raise ValueError(f"Windows editor gate requires integrated build: {name}")
        if "prepare-validation" in selected or "validation-acceptance" in selected:
            required = ("prepare-validation", "mcp-ui-build", "validation-acceptance")
            if (
                not all(a in selected for a in required)
                or [selected.index(a) for a in required]
                != sorted(selected.index(a) for a in required)
                or "package-assistant-preview" in selected
                or "desktop-build" in selected
            ):
                raise ValueError(
                    f"Legacy validation worker requires isolated paired gate: {name}"
                )
        if (
            "prepare-linked-validation" in selected
            or "linked-validation-acceptance" in selected
        ):
            builds = [a for a in ("desktop-build", "mcp-ui-build") if a in selected]
            if (
                len(builds) != 1
                or "prepare-linked-validation" not in selected
                or "linked-validation-acceptance" not in selected
                or not (
                    selected.index("prepare-linked-validation")
                    < selected.index(builds[0])
                    < selected.index("linked-validation-acceptance")
                )
                or "prepare-validation" in selected
                or "validation-acceptance" in selected
            ):
                raise ValueError(
                    f"Linked validation requires exact application gate: {name}"
                )
        platforms = profile["platforms"]
        if (
            not platforms
            or platforms[0] != "linux"
            or len(set(platforms)) != len(platforms)
            or not set(platforms) <= set(PLATFORMS)
        ):
            raise ValueError(f"Invalid platform list: {name}")
        if bool(profile.get("gui")) != any(
            a in selected
            for a in ("ui-test", "desktop-e2e", "mcp-ui-test", "wasm-cad-test")
        ):
            raise ValueError(f"Incorrect GUI declaration: {name}")
        secondary = profile.get("secondary_profile")
        if len(platforms) > 1:
            if (
                secondary not in profiles
                or profiles[secondary]["platforms"] != ["linux"]
                or profiles[secondary].get("gui")
            ):
                raise ValueError(f"Invalid secondary profile: {name}")
        elif secondary is not None:
            raise ValueError(f"Unexpected secondary profile: {name}")
    workers = config["runner"].get("native_workers", {})
    if set(workers) != set(PLATFORMS) or any(
        type(n) is not int or not 1 <= n <= 4 for n in workers.values()
    ):
        raise ValueError("Native worker count must be 1–4 for each platform")
    tc = config["toolchain"]
    if set(tc["host"]) != set(PLATFORMS):
        raise ValueError("Missing host platform")
    for asset in tc["host"].values():
        if not re.fullmatch(r"[0-9a-f]{64}", asset["sha256"]):
            raise ValueError("Invalid host checksum")
        if not re.fullmatch(r"[a-zA-Z0-9._-]+", asset["name"]):
            raise ValueError("Invalid host archive name")
    return config


def resolve(actions: dict, selected: Iterable[str]) -> list[str]:
    """Resolve action dependencies once in execution order and reject cycles."""
    ordered, active = [], set()

    def visit(name):
        if name not in actions:
            raise ValueError(f"Unknown action: {name}")
        if name in active:
            raise ValueError(f"Action cycle: {name}")
        if name in ordered:
            return
        active.add(name)
        for dependency in actions[name]["needs"]:
            visit(dependency)
        active.remove(name)
        ordered.append(name)

    for name in selected:
        visit(name)
    return ordered


def select(config: dict, explicit: str | None = None) -> str:
    """Return an existing explicit or configured build profile."""
    name = explicit or config["selected_profile"]
    if name not in config["profiles"]:
        raise ValueError(f"Unknown profile: {name}")
    return name
