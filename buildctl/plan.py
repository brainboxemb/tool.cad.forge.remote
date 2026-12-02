"""Validate and resolve the action graph."""
import re
from pathlib import Path
import yaml

ACTIONS = frozenset("validate dependencies unit stub prepare-forge runtime worker-build host native-test ui-build ui-test desktop-build desktop-native desktop-e2e".split())
PLATFORMS = ("linux", "windows", "macos")


def resolve(actions, selected):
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


def load_config(path):
    config = yaml.safe_load(Path(path).read_text(encoding="utf-8"))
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
        platforms = profile["platforms"]
        if not platforms or platforms[0] != "linux" or len(set(platforms)) != len(platforms) or not set(platforms) <= set(PLATFORMS):
            raise ValueError(f"Invalid platform list: {name}")
        if bool(profile.get("gui")) != any(a in selected for a in ("ui-test", "desktop-e2e")):
            raise ValueError(f"Incorrect GUI declaration: {name}")
        secondary = profile.get("secondary_profile")
        if len(platforms) > 1:
            if secondary not in profiles or profiles[secondary]["platforms"] != ["linux"] or profiles[secondary].get("gui"):
                raise ValueError(f"Invalid secondary profile: {name}")
        elif secondary is not None:
            raise ValueError(f"Unexpected secondary profile: {name}")
    tc = config["toolchain"]
    if set(tc["host"]) != set(PLATFORMS):
        raise ValueError("Missing host platform")
    for asset in tc["host"].values():
        if not re.fullmatch(r"[0-9a-f]{64}", asset["sha256"]):
            raise ValueError("Invalid host checksum")
        if not re.fullmatch(r"[a-zA-Z0-9._-]+", asset["name"]):
            raise ValueError("Invalid host archive name")
    return config


def select(config, explicit=None, title=""):
    prefix = re.match(r"^\[([a-z-]+)\]", title)
    name = explicit or (prefix.group(1) if prefix and prefix.group(1) in config["profiles"] else config["default_profile"])
    if name not in config["profiles"]:
        raise ValueError(f"Unknown profile: {name}")
    return name
