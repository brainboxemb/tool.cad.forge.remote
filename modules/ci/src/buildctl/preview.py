"""Package only the exact binary that passed real independent CAD geometry."""
import hashlib
import json
from pathlib import Path
import platform
import re
import shutil
import subprocess
from . import validation_package, package_checksums
from .identity import package_version


REQUIRED_NATIVE_CASES = frozenset({
    "box", "parametric_box", "sketch_plate", "component",
    "invalid_dimension", "syntax_error", "slot_straight", "slot_arc_center", "slot_arc_three_point",
    "consumer_plate", "consumer_bracket", "hole_face", "face_through",
    "shape_pattern_linear", "shape_pattern_rectangular", "shape_pattern_circular",
    "direct_vent_pattern", "bolted_flange",
    "component_enum_fillet", "component_enum_chamfer", "component_enum_sharp",
})


REQUIRED_ASSISTANT_CASES = {
    "linux-gui": frozenset({"assistant-connect-two-turns-stream-config-cancel-cleanup",
        "assistant-mcp-source-grant-tab-revoke","assistant-mcp-disconnect-revokes",
        "proposal-local-apply-origin-guard","application-close-revokes"}),
    "windows-process": frozenset({"job-normal","job-leader-exits","job-blocked","job-oversize","chat","npm-node"}),
}


def verify_assistant(proof, features, digest, identity, system):
    gate={"Linux":"linux-gui","Windows":"windows-process"}.get(system)
    if gate is None or features!={"native_runtime":True,"incoming_mcp":True,"assistant_connect":True}:
        raise ValueError("Assistant preview requires combined native and Assistant features")
    if (proof.get("result")!="passed" or proof.get("gate")!=gate or
            proof.get("binary_sha256")!=digest or proof.get("build_identity")!=identity or
            not REQUIRED_ASSISTANT_CASES[gate]<=set(proof.get("cases",[]))):
        raise ValueError("Missing or mismatched Assistant qualification")


def package(root: Path, binary: Path, config: dict, *, assistant=False) -> dict:
    evidence = json.loads((root / "native-headless-evidence.json").read_text(encoding="utf-8"))
    digest = hashlib.sha256(binary.read_bytes()).hexdigest()
    if evidence.get("result") != "passed" or evidence.get("binary_sha256") != digest:
        raise ValueError("Preview binary does not match successful native acceptance evidence")
    cases = evidence.get("cases", {})
    if set(cases) != REQUIRED_NATIVE_CASES or any(case.get("result") != "passed" for case in cases.values()):
        raise ValueError("Incomplete native geometry acceptance")
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    identity = json.loads((root / "build/build-identity.json").read_text(encoding="utf-8"))
    embedded = json.loads(subprocess.check_output([str(binary.resolve()), "--version-json"], text=True, encoding="utf-8", timeout=15))
    if identity != embedded or identity["remote_commit"] != revision or identity["runtime"]["revision"] != config["shared_runtime"]["revision"]:
        raise ValueError("Preview identity differs from exact tested binary or pinned checkout")
    if assistant:
        proof=json.loads((root / "build/assistant-preview-evidence.json").read_text(encoding="utf-8"))
        features=json.loads(subprocess.check_output([str(binary.resolve()),"--features-json"],text=True,encoding="utf-8",timeout=15))
        verify_assistant(proof,features,digest,identity,platform.system())
        validation_manifest, validation_proof = validation_package.verify_pair(root,binary,identity)
        if platform.system()=="Linux" and "assistant-model-validate-and-correct" not in proof["cases"]:
            raise ValueError("Missing actual Assistant/Editor validation acceptance")
    output = copy_common(root, binary, "docs/preview/assistant.md" if assistant else "docs/preview/README.md")
    examples = output / "examples"
    shutil.copytree(root / "tests/fixtures/models", examples, ignore=shutil.ignore_patterns("README.md", "__pycache__", "*.pyc"))
    (examples / "box.py").write_text("from forge import Box\nmodel = Box(20, 10, 5)\n", encoding="utf-8")
    (examples / "syntax_error.py").write_text("from forge import Box\nmodel = Box(\n", encoding="utf-8")
    (examples / "invalid_box.py").write_text("from forge import Box\nmodel = Box(0, 10, 5)\n", encoding="utf-8")
    version = package_version(root)
    manifest = {"status": "experimental-native-preview", "platform": platform.system(), "version": version,
                "remote_commit": revision, "shared_runtime": config["shared_runtime"],
                "build_identity": identity,
                "solidcraft": config["toolchain"]["solidcraft"],
                "binary": binary.name, "binary_sha256": digest,
                "native_cases": sorted(cases),
                "gui_qualification": "linux-only; Windows UI is manual preview acceptance"}
    if assistant:
        manifest["status"]="experimental-assistant-preview"
        manifest["features"]=features
        manifest["assistant_qualification"]=proof["gate"]
        manifest["validation_worker"]=validation_manifest
        shutil.copy2(binary.parent / validation_package.NAME, output / validation_package.NAME)
        shutil.copy2(root / "build/validation-worker.json",output / "validation-worker.json")
        shutil.copy2(root / "build/validation-acceptance.json",output / "validation-acceptance.json")
        shutil.copy2(root / "build/assistant-preview-evidence.json",output / "assistant-preview-evidence.json")
    (output / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    shutil.copy2(root / "native-headless-evidence.json", output / "native-headless-evidence.json")
    (output / "BUILD_ID.txt").write_text(identity["archive_id"] + "\n", encoding="utf-8")
    # Recheck the distributed copies, not just the previously tested inputs.
    if package_checksums.digest(output / binary.name) != manifest["binary_sha256"]:
        raise ValueError("Copied Remote binary differs from qualified executable")
    if assistant and package_checksums.digest(output / validation_package.NAME) != validation_manifest["executable_sha256"]:
        raise ValueError("Copied validation worker differs from qualified executable")
    package_checksums.write(output)
    return manifest



def copy_common(root, binary, readme):
    output = root / "build/preview"
    if output.exists():
        shutil.rmtree(output)
    output.mkdir(parents=True)
    shutil.copy2(binary, output / binary.name)
    shutil.copy2(root / readme, output / "README.md")
    shutil.copy2(root / "CHANGELOG.md", output / "CHANGELOG.md")
    for notice in ("LICENSE", "NOTICE.md"):
        shutil.copy2(root / notice, output / notice)
    shutil.copytree(root / "LICENSES", output / "LICENSES")
    for manual in ("user_manual.md", "developer_manual.md"):
        shutil.copy2(root / "docs" / manual, output / manual)
    return output


def verify_wasm(proof, private, editor, publication, features, digest, identity, guest, system):
    """Pure guard for the explicit Windows WASM-only developer preview."""
    from .wasm_cad import PUBLICATION_CASES, EDITOR_CASES, WINDOWS_EDITOR_CASES
    if system != "Windows" or features != {
            "native_runtime": False, "incoming_mcp": False, "assistant_connect": False}:
        raise ValueError("WASM preview requires the separately qualified Windows feature set")
    def sha256(value):
        return isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value) is not None

    # Missing hashes must never compare equal simply because both are absent.
    required = ("cli_sha256", "consumer_sha256", "experimental_lock_sha256")
    if (identity.get("platform") != "windows"
            or not sha256(digest) or not sha256(guest.get("lock_sha256"))
            or not sha256(guest.get("identity", {}).get("sha256"))
            or guest.get("forge_step") != identity["forge"]["step"]
            or guest.get("identity", {}).get("abi") != 1
            or any(not sha256(proof.get(key)) or private.get(key) != proof[key] for key in required)
            or any(not sha256(proof.get(key)) for key in
                   ("private_verification_sha256", "editor_report_sha256", "publication_report_sha256"))
            or not sha256(private.get("report_sha256"))):
        raise ValueError("Missing or invalid exact Windows qualification identities")
    if (proof.get("result") != "passed"
            or proof.get("scope") != "actual Windows owner publication and local editor; no package"
            or proof.get("editor_sha256") != digest or proof.get("build_identity") != identity
            or proof.get("editor_identity") != guest
            or guest.get("schema") != 1
            or guest.get("identity", {}).get("runtime_revision") != identity["runtime"]["revision"]
            or guest.get("identity", {}).get("forge_revision") != identity["forge"]["revision"]
            or proof.get("editor_cases") != EDITOR_CASES + WINDOWS_EDITOR_CASES
            or proof.get("publication_cases") != PUBLICATION_CASES):
        raise ValueError("Missing or mismatched Windows editor qualification")
    if (private.get("result") != "passed" or private.get("platform") != "win32"
            or private.get("scope") != "public Runtime private CAD; no publication"
            or private.get("build_identity") != identity or private.get("identity") != guest
            or editor.get("result") != "passed" or editor.get("cases") != proof["editor_cases"]
            or publication.get("result") != "passed"
            or [r.get("case") for r in publication.get("cases", [])] != PUBLICATION_CASES
            or [r.get("published") for r in publication["cases"]] !=
                [False, False, False, False, False, True, True, False, False]
            or not all(r.get("original_preserved") is True for r in publication["cases"])):
        raise ValueError("Missing or mismatched private/desktop acceptance evidence")


def package_wasm(root: Path, binary: Path, config: dict) -> dict:
    """Package only the exact separately qualified experimental Windows editor."""
    from .wasm_cad import verify_generic_results
    build = root / "build"
    digest = package_checksums.digest(binary)
    proof_path = build / "wasm-windows-editor-verification.json"
    private_path = build / "wasm-generic-private-verification.json"
    private_report = build / "wasm-generic-private-results.json"
    editor_path = build / "wasm-editor-results.json"
    publication_path = build / "wasm-publication-results.json"
    proof, private, actual, editor, publication = [
        json.loads(p.read_text(encoding="utf-8")) for p in
        (proof_path, private_path, private_report, editor_path, publication_path)]
    identity = json.loads((build / "build-identity.json").read_text(encoding="utf-8"))
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    def embedded(flag):
        return json.loads(subprocess.check_output([str(binary.resolve()), flag],
                                                   text=True, encoding="utf-8", timeout=15))
    if (embedded("--version-json") != identity or identity["remote_commit"] != revision
            or identity["runtime"]["revision"] != config["shared_runtime"]["revision"]):
        raise ValueError("WASM preview identity differs from exact tested binary or pinned checkout")
    guest = embedded("--wasm-identity-json")
    features = embedded("--features-json")
    verify_wasm(proof, private, editor, publication, features, digest, identity, guest, platform.system())
    report_hashes = {
        proof_path: package_checksums.digest(proof_path),
        private_path: proof["private_verification_sha256"],
        private_report: private["report_sha256"],
        editor_path: proof["editor_report_sha256"],
        publication_path: proof["publication_report_sha256"],
    }
    for path, expected in (*report_hashes.items(),
                           (root / "tests/wasm-cad/Cargo.lock", proof["experimental_lock_sha256"])):
        if package_checksums.digest(path) != expected:
            raise ValueError(f"WASM preview qualification input changed: {path.name}")
    cases = verify_generic_results(actual)
    if (actual["result"] != "passed" or actual["scope"] != private["scope"]
            or (private["generic_cases"], private["catalog_cases"], private["csg_catalog_cases"]) != cases):
        raise ValueError("Incomplete real private CAD acceptance")
    output = copy_common(root, binary, "docs/preview/wasm.md")
    examples = output / "examples"
    examples.mkdir()
    for model in ("simple-box", "csg-cube"):
        shutil.copy2(root / "tests/fixtures/catalog" / model / "model.py", examples / (model + ".py"))
    (examples / "box.py").write_text("from forge import Box\nmodel = Box(20, 10, 5)\n", encoding="utf-8")
    # Only bounded qualification reports, not the host process logs or CAD files.
    for path, expected in report_hashes.items():
        destination = output / path.name
        shutil.copy2(path, destination)
        if package_checksums.digest(destination) != expected:
            raise ValueError(f"Copied qualification report changed: {path.name}")
    manifest = {
        "status": "experimental-wasm-preview", "platform": "Windows",
        "version": package_version(root), "remote_commit": revision,
        "shared_runtime": config["shared_runtime"], "build_identity": identity,
        "solidcraft": config["toolchain"]["solidcraft"], "binary": binary.name,
        "binary_sha256": digest, "features": features, "runtime_guest": guest,
        "editor_cases": proof["editor_cases"], "publication_cases": proof["publication_cases"],
        "private_cases": [name for group in cases for name in group],
        "qualification_sha256": {path.name: expected for path, expected in report_hashes.items()},
        "manual_acceptance": "not-run", "distribution_audit": "open; developer preview only",
        "mode": "explicit WASM (experimental); Native and Assistant not included",
    }
    (output / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    (output / "BUILD_ID.txt").write_text(identity["archive_id"] + "\n", encoding="utf-8")
    if package_checksums.digest(output / binary.name) != digest:
        raise ValueError("Copied Remote binary differs from qualified executable")
    package_checksums.write(output)
    package_checksums.verify(output)
    return manifest
