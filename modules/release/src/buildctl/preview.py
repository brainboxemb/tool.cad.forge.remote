"""Package only the exact binary that passed real independent CAD geometry."""

import hashlib
import json
import platform
import shutil
import subprocess
from pathlib import Path

from . import package_checksums, validation_package
from .identity import package_version

REQUIRED_NATIVE_CASES = frozenset(
    {
        "box",
        "parametric_box",
        "sketch_plate",
        "component",
        "invalid_dimension",
        "syntax_error",
        "slot_straight",
        "slot_arc_center",
        "slot_arc_three_point",
        "consumer_plate",
        "consumer_bracket",
        "hole_face",
        "face_through",
        "shape_pattern_linear",
        "shape_pattern_rectangular",
        "shape_pattern_circular",
        "direct_vent_pattern",
        "bolted_flange",
        "component_enum_fillet",
        "component_enum_chamfer",
        "component_enum_sharp",
        "assembly_decorator",
        "tapered_box",
        "native_boss",
    }
)


REQUIRED_ASSISTANT_CASES = {
    "linux-gui": frozenset(
        {
            "assistant-connect-two-turns-stream-config-cancel-cleanup",
            "assistant-mcp-source-grant-tab-revoke",
            "assistant-mcp-disconnect-revokes",
            "proposal-local-apply-origin-guard",
            "application-close-revokes",
        }
    ),
    "windows-process": frozenset(
        {
            "job-normal",
            "job-leader-exits",
            "job-blocked",
            "job-oversize",
            "chat",
            "npm-node",
        }
    ),
}


def verify_assistant(
    proof: dict, features: dict, digest: str, identity: dict, system: str
) -> None:
    """Require Assistant acceptance evidence matching the exact executable and platform."""
    gate = {"Linux": "linux-gui", "Windows": "windows-process"}.get(system)
    if gate is None or features != {
        "native_runtime": True,
        "incoming_mcp": True,
        "assistant_connect": True,
    }:
        raise ValueError(
            "Assistant preview requires combined native and Assistant features"
        )
    if (
        proof.get("result") != "passed"
        or proof.get("gate") != gate
        or proof.get("binary_sha256") != digest
        or proof.get("build_identity") != identity
        or not REQUIRED_ASSISTANT_CASES[gate] <= set(proof.get("cases", []))
    ):
        raise ValueError("Missing or mismatched Assistant qualification")


def package(root: Path, binary: Path, config: dict, *, assistant: bool = False) -> dict:
    """Package the exact accepted executable, evidence and required documentation."""
    evidence = json.loads(
        (root / "native-headless-evidence.json").read_text(encoding="utf-8")
    )
    digest = hashlib.sha256(binary.read_bytes()).hexdigest()
    if evidence.get("result") != "passed" or evidence.get("binary_sha256") != digest:
        raise ValueError(
            "Preview binary does not match successful native acceptance evidence"
        )
    cases = evidence.get("cases", {})
    if set(cases) != REQUIRED_NATIVE_CASES or any(
        case.get("result") != "passed" for case in cases.values()
    ):
        raise ValueError("Incomplete native geometry acceptance")
    revision = subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=root, text=True
    ).strip()
    identity = json.loads(
        (root / "build/build-identity.json").read_text(encoding="utf-8")
    )
    embedded = json.loads(
        subprocess.check_output(
            [str(binary.resolve()), "--version-json"],
            text=True,
            encoding="utf-8",
            timeout=15,
        )
    )
    if (
        identity != embedded
        or identity["remote_commit"] != revision
        or identity["runtime"]["revision"] != config["shared_runtime"]["revision"]
    ):
        raise ValueError(
            "Preview identity differs from exact tested binary or pinned checkout"
        )
    if assistant:
        proof = json.loads(
            (root / "build/assistant-preview-evidence.json").read_text(encoding="utf-8")
        )
        features = json.loads(
            subprocess.check_output(
                [str(binary.resolve()), "--features-json"],
                text=True,
                encoding="utf-8",
                timeout=15,
            )
        )
        verify_assistant(proof, features, digest, identity, platform.system())
        validation_manifest, validation_proof = validation_package.verify_pair(
            root, binary, identity
        )
        if (
            platform.system() == "Linux"
            and "assistant-model-validate-and-correct" not in proof["cases"]
        ):
            raise ValueError("Missing actual Assistant/Editor validation acceptance")
    output = root / "build/preview"
    if output.exists():
        shutil.rmtree(output)
    output.mkdir(parents=True)
    shutil.copy2(binary, output / binary.name)
    shutil.copy2(
        root / ("docs/preview/assistant.md" if assistant else "docs/preview/README.md"),
        output / "README.md",
    )
    shutil.copy2(root / "CHANGELOG.md", output / "CHANGELOG.md")
    for notice in ("LICENSE", "NOTICE.md"):
        shutil.copy2(root / notice, output / notice)
    shutil.copytree(root / "LICENSES", output / "LICENSES")
    for manual in ("user_manual.md", "developer_manual.md"):
        shutil.copy2(root / "docs" / manual, output / manual)
    examples = output / "examples"
    shutil.copytree(
        root / "tests/fixtures/models",
        examples,
        ignore=shutil.ignore_patterns("README.md", "__pycache__", "*.pyc"),
    )
    (examples / "box.py").write_text(
        "from forge import Box\nmodel = Box(20, 10, 5)\n", encoding="utf-8"
    )
    (examples / "syntax_error.py").write_text(
        "from forge import Box\nmodel = Box(\n", encoding="utf-8"
    )
    (examples / "invalid_box.py").write_text(
        "from forge import Box\nmodel = Box(0, 10, 5)\n", encoding="utf-8"
    )
    version = package_version(root)
    manifest = {
        "status": "experimental-native-preview",
        "platform": platform.system(),
        "version": version,
        "remote_commit": revision,
        "shared_runtime": config["shared_runtime"],
        "build_identity": identity,
        "solidcraft": config["toolchain"]["solidcraft"],
        "binary": binary.name,
        "binary_sha256": digest,
        "native_cases": sorted(cases),
        "gui_qualification": "linux-only; Windows UI is manual preview acceptance",
    }
    if assistant:
        manifest["status"] = "experimental-assistant-preview"
        manifest["features"] = features
        manifest["assistant_qualification"] = proof["gate"]
        manifest["validation_worker"] = validation_manifest
        shutil.copy2(
            binary.parent / validation_package.NAME, output / validation_package.NAME
        )
        shutil.copy2(
            root / "build/validation-worker.json", output / "validation-worker.json"
        )
        shutil.copy2(
            root / "build/validation-acceptance.json",
            output / "validation-acceptance.json",
        )
        shutil.copy2(
            root / "build/assistant-preview-evidence.json",
            output / "assistant-preview-evidence.json",
        )
    (output / "manifest.json").write_text(
        json.dumps(manifest, indent=2), encoding="utf-8"
    )
    shutil.copy2(
        root / "native-headless-evidence.json", output / "native-headless-evidence.json"
    )
    (output / "BUILD_ID.txt").write_text(
        identity["archive_id"] + "\n", encoding="utf-8"
    )
    # Recheck the distributed copies, not just the previously tested inputs.
    if package_checksums.digest(output / binary.name) != manifest["binary_sha256"]:
        raise ValueError("Copied Remote binary differs from qualified executable")
    if (
        assistant
        and package_checksums.digest(output / validation_package.NAME)
        != validation_manifest["executable_sha256"]
    ):
        raise ValueError("Copied validation worker differs from qualified executable")
    package_checksums.write(output)
    return manifest
