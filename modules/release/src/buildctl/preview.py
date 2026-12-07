"""Package only the exact binary that passed real independent CAD geometry."""

import hashlib
import json
import platform
import re
import shutil
import subprocess
from pathlib import Path

from . import package_checksums, validation_package, wasm_cad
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
        "text2d_raised",
        "text2d_recessed",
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


def package(
    root: Path,
    binary: Path,
    config: dict,
    *,
    assistant: bool = False,
    wasm: bool = False,
) -> dict:
    """Package the exact accepted executable, evidence and required documentation."""
    if wasm and not assistant:
        raise ValueError("Integrated WASM preview requires paired Assistant acceptance")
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
    if wasm:
        wasm_proof = wasm_cad.verify_integrated_preview(
            root, binary, identity, platform.system()
        )
    notices, notice_identity = _runtime_notices(root, identity)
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
    runtime_notices = output / "LICENSES/runtime"
    runtime_notices.mkdir()
    for name, data in notices.items():
        (runtime_notices / name).write_bytes(data)
    for manual in ("user_manual.md", "developer_manual.md"):
        shutil.copy2(root / "docs" / manual, output / manual)
    examples = output / "examples"
    shutil.copytree(
        root / "tests/fixtures/models",
        examples,
        ignore=shutil.ignore_patterns("README.md", "__pycache__", "*.pyc"),
    )
    (examples / "box.py").write_text(
        "from cbpf import Box\nmodel = Box(20, 10, 5)\n", encoding="utf-8"
    )
    (examples / "syntax_error.py").write_text(
        "from cbpf import Box\nmodel = Box(\n", encoding="utf-8"
    )
    (examples / "invalid_box.py").write_text(
        "from cbpf import Box\nmodel = Box(0, 10, 5)\n", encoding="utf-8"
    )
    shutil.copytree(root / "tests/fixtures/projects", examples / "projects")
    version = package_version(root)
    manifest = {
        "status": "experimental-native-preview",
        "platform": platform.system(),
        "version": version,
        "remote_commit": revision,
        "shared_runtime": config["shared_runtime"],
        "runtime_notices": notice_identity,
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
    if wasm:
        manifest["status"] = "experimental-integrated-preview"
        manifest["wasm_execution"] = wasm_proof["editor_identity"]
        manifest["gui_qualification"] = (
            "actual local WASM editor and project publication; "
            "Assistant/provider manual acceptance separate"
        )
        for name in (
            "wasm-cad-verification.json",
            "wasm-publication-results.json",
            "wasm-editor-results.json",
            "wasm-editor.png",
        ):
            shutil.copy2(root / "build" / name, output / name)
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


def _runtime_notices(root: Path, identity: dict) -> tuple[dict, dict]:
    """Collect original notice bytes from the exact pinned Runtime Git object."""
    runtime = root / ".deps/forge-runtime"
    revision = identity["runtime"]["revision"]
    forge_revision = identity["forge"]["revision"]
    if not all(
        re.fullmatch(r"[a-f0-9]{40}", value) for value in (revision, forge_revision)
    ):
        raise ValueError("Invalid immutable Runtime or CBPF notice identity")

    def git(*args):
        return subprocess.check_output(["git", "-C", str(runtime), *args], timeout=30)

    if (
        Path(git("rev-parse", "--show-toplevel").decode().strip()).resolve()
        != runtime.resolve()
        or git("rev-parse", "HEAD").decode().strip() != revision
    ):
        raise ValueError("Runtime notices differ from the pinned checkout")
    files = {
        "LICENSE": "LICENSE",
        "RustPython-MIT.txt": "LICENSES/RustPython-MIT.txt",
        "Python-PSF.txt": "LICENSES/Python-PSF.txt",
        "source-status.json": "LICENSES/source-status.json",
    }
    try:
        notices = {
            name: git("show", f"{revision}:{path}") for name, path in files.items()
        }
    except subprocess.CalledProcessError as error:
        raise ValueError("Missing committed Runtime notice") from error
    source_status = json.loads(notices["source-status.json"])
    status = source_status["forge_dev"]
    if (
        source_status["schema"] != 1
        or status["revision"] != forge_revision
        or not isinstance(status["license"], str)
        or type(status["redistribution_approved"]) is not bool
        or not all(notices.values())
    ):
        raise ValueError("Incomplete or mismatched CBPF notice identity")
    return notices, {
        "runtime_revision": revision,
        "forge_revision": forge_revision,
        "files": {
            name: hashlib.sha256(data).hexdigest() for name, data in notices.items()
        },
        "forge_license": status["license"],
        "forge_redistribution_approved": status["redistribution_approved"],
        "complete_distribution_audit": False,
    }
