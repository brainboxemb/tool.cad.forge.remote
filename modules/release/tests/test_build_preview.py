"""Packaging guard tests without running a CAD engine or compiling a binary."""

import hashlib
import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from buildctl import package_checksums
from buildctl.preview import (
    REQUIRED_ASSISTANT_CASES,
    _runtime_notices,
    package,
    verify_assistant,
)

NATIVE_CASES = (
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
)


class PreviewTests(unittest.TestCase):
    def test_assistant_preview_requires_exact_platform_features_and_cases(self):
        features = {
            "native_runtime": True,
            "incoming_mcp": True,
            "assistant_connect": True,
        }
        identity = {"remote_commit": "a" * 40}
        for system, gate in (("Windows", "windows-process"), ("Linux", "linux-gui")):
            proof = {
                "result": "passed",
                "gate": gate,
                "cases": sorted(REQUIRED_ASSISTANT_CASES[gate]),
                "binary_sha256": "a" * 64,
                "build_identity": identity,
            }
            verify_assistant(proof, features, "a" * 64, identity, system)
            for invalid in (
                dict(proof, cases=[]),
                dict(proof, result="failed"),
                dict(proof, binary_sha256="wrong"),
                dict(proof, build_identity={}),
                dict(proof, gate="wrong"),
            ):
                with self.assertRaises(ValueError):
                    verify_assistant(invalid, features, "a" * 64, identity, system)
            with self.assertRaises(ValueError):
                verify_assistant(
                    proof,
                    dict(features, assistant_connect=False),
                    "a" * 64,
                    identity,
                    system,
                )

    def test_exact_tested_binary_required(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binary = root / "forge-cad-remote.exe"
            binary.write_bytes(b"fixture")
            evidence = root / "native-headless-evidence.json"
            evidence.write_text(json.dumps({"result": "failed"}))
            with self.assertRaises(ValueError):
                package(root, binary, {})
            evidence.write_text(
                json.dumps({"result": "passed", "binary_sha256": "wrong"})
            )
            with self.assertRaises(ValueError):
                package(root, binary, {})
            self.assertFalse((root / "build/preview").exists())

    def test_incomplete_or_failed_native_cases_cannot_package(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binary = root / "forge-cad-remote.exe"
            binary.write_bytes(b"fixture")
            digest = hashlib.sha256(binary.read_bytes()).hexdigest()
            complete = {name: {"result": "passed"} for name in NATIVE_CASES}
            for cases in (
                {"box": {"result": "passed"}},
                {
                    k: v
                    for k, v in complete.items()
                    if not k.startswith("component_enum_")
                },
                dict(complete, component_enum_sharp={"result": "failed"}),
                {k: v for k, v in complete.items() if k != "native_boss"},
                dict(complete, syntax_error={"result": "failed"}),
                dict(complete, unexpected={"result": "passed"}),
            ):
                (root / "native-headless-evidence.json").write_text(
                    json.dumps(
                        {"result": "passed", "binary_sha256": digest, "cases": cases}
                    )
                )
                with self.assertRaisesRegex(
                    ValueError, "Incomplete native geometry acceptance"
                ):
                    package(root, binary, {})
                self.assertFalse((root / "build/preview").exists())

    def test_preview_includes_provenance_and_examples(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binary = root / "forge-cad-remote.exe"
            binary.write_bytes(b"fixture")
            digest = hashlib.sha256(binary.read_bytes()).hexdigest()
            (root / "native-headless-evidence.json").write_text(
                json.dumps(
                    {
                        "result": "passed",
                        "binary_sha256": digest,
                        "cases": {name: {"result": "passed"} for name in NATIVE_CASES},
                    }
                )
            )
            (root / "docs/preview").mkdir(parents=True)
            (root / "docs/preview/README.md").write_text("Instructions")
            (root / "Cargo.toml").write_text(
                '[package]\nversion.workspace = true\n[workspace.package]\nversion = "0.1.0"\n',
                encoding="utf-8",
            )
            (root / "CHANGELOG.md").write_text(
                "# Changelog\n\n## [Unreleased]\n", encoding="utf-8"
            )
            for manual in ("user_manual.md", "developer_manual.md"):
                (root / "docs" / manual).write_text(manual, encoding="utf-8")
            (root / "LICENSE").write_text("Project license", encoding="utf-8")
            (root / "NOTICE.md").write_text("Attribution", encoding="utf-8")
            (root / "LICENSES").mkdir()
            (root / "LICENSES/solidcraft-MIT.txt").write_text(
                "Upstream license", encoding="utf-8"
            )
            (root / "tests/fixtures/models").mkdir(parents=True)
            (root / "tests/fixtures/models/parameter_box.py").write_text("# Example")
            project = root / "tests/fixtures/projects/simple_box/cbpf"
            project.mkdir(parents=True)
            (project / "proj.yml").write_text("schema: 1\nentry: model.py\n")
            (project / "model.py").write_text("import Helper\n")
            (project / "Helper.py").write_text("value = 1\n")
            (root / "build").mkdir()
            _, runtime_revision, original = _notice_fixture(root)
            identity = {
                "remote_commit": "a" * 40,
                "runtime": {"revision": runtime_revision},
                "forge": {"revision": "c" * 40},
                "archive_id": "example-dev-build",
            }
            (root / "build/build-identity.json").write_text(json.dumps(identity))
            real_git = subprocess.check_output

            def command(args, **kwargs):
                if args[0] == "git" and "-C" in args:
                    return real_git(args, **kwargs)
                if args[0] == "git":
                    return "a" * 40
                return json.dumps(identity)

            with patch("buildctl.preview.subprocess.check_output", side_effect=command):
                manifest = package(
                    root,
                    binary,
                    {
                        "shared_runtime": {"revision": runtime_revision},
                        "toolchain": {"solidcraft": "0.54.1"},
                    },
                )
            output = root / "build/preview"
            self.assertEqual((output / binary.name).read_bytes(), b"fixture")
            self.assertEqual(manifest["binary_sha256"], digest)
            self.assertEqual(manifest["version"], "0.1.0")
            self.assertEqual(manifest["build_identity"], identity)
            self.assertEqual(
                (output / "BUILD_ID.txt").read_text().strip(), "example-dev-build"
            )
            self.assertTrue((output / "examples/box.py").is_file())
            self.assertTrue((output / "examples/invalid_box.py").is_file())
            for name in ("proj.yml", "model.py", "Helper.py"):
                self.assertEqual(
                    (output / "examples/projects/simple_box/cbpf" / name).read_bytes(),
                    (project / name).read_bytes(),
                )
            self.assertTrue((output / "manifest.json").is_file())
            package_checksums.verify(output)
            self.assertEqual(
                manifest["runtime_notices"]["runtime_revision"], runtime_revision
            )
            self.assertFalse(manifest["runtime_notices"]["complete_distribution_audit"])
            self.assertFalse(
                manifest["runtime_notices"]["forge_redistribution_approved"]
            )
            for name, data in original.items():
                self.assertEqual(
                    (output / "LICENSES/runtime" / name).read_bytes(), data
                )
                self.assertEqual(
                    manifest["runtime_notices"]["files"][name],
                    hashlib.sha256(data).hexdigest(),
                )
            self.assertIn(
                f"{digest}  {binary.name}\n",
                (output / "SHA256SUMS").read_text(encoding="utf-8"),
            )
            self.assertEqual(
                (output / "CHANGELOG.md").read_bytes(),
                (root / "CHANGELOG.md").read_bytes(),
            )
            self.assertTrue((output / "examples/syntax_error.py").is_file())
            for path in ("LICENSE", "NOTICE.md", "LICENSES/solidcraft-MIT.txt"):
                self.assertEqual(
                    (output / path).read_bytes(), (root / path).read_bytes()
                )
            for manual in ("user_manual.md", "developer_manual.md"):
                self.assertEqual((output / manual).read_text(encoding="utf-8"), manual)

            # Exercise the actual packager for the new single-executable variants.
            from buildctl.validation_package import NAME

            (root / "docs/preview/assistant.md").write_text("Assistant")
            (root / NAME).write_bytes(b"stale legacy worker")
            validation_manifest = {"identity": {"guest_sha256": "f" * 64}}
            validation_proof = {"no_sibling": True}
            (root / "build/validation-guest.json").write_text(
                json.dumps(validation_manifest)
            )
            (root / "build/linked-validation-acceptance.json").write_text(
                json.dumps(validation_proof)
            )
            features = {
                "native_runtime": True,
                "incoming_mcp": True,
                "assistant_connect": True,
            }
            (root / "build/assistant-preview-evidence.json").write_text(
                json.dumps(
                    {
                        "result": "passed",
                        "gate": "windows-process",
                        "cases": sorted(REQUIRED_ASSISTANT_CASES["windows-process"]),
                        "binary_sha256": digest,
                        "build_identity": identity,
                    }
                )
            )
            wasm_proof = {"editor_identity": {"identity": {"abi": 3}}}
            for name in (
                "wasm-cad-verification.json",
                "wasm-publication-results.json",
                "wasm-editor-results.json",
                "wasm-editor.png",
            ):
                (root / "build" / name).write_bytes(b"qualified fixture")

            def assistant_command(args, **kwargs):
                if args[-1] == "--features-json":
                    return json.dumps(features)
                return command(args, **kwargs)

            with (
                patch(
                    "buildctl.preview.subprocess.check_output",
                    side_effect=assistant_command,
                ),
                patch("buildctl.preview.platform.system", return_value="Windows"),
                patch(
                    "buildctl.validation_package.verify_linked",
                    return_value=(validation_manifest, validation_proof),
                ) as linked,
                patch(
                    "buildctl.validation_package.verify_pair",
                    side_effect=AssertionError("Legacy worker must not be used"),
                ),
                patch(
                    "buildctl.wasm_cad.verify_integrated_preview",
                    return_value=wasm_proof,
                ),
            ):
                for wasm in (False, True):
                    manifest = package(
                        root,
                        binary,
                        {
                            "shared_runtime": {"revision": runtime_revision},
                            "toolchain": {"solidcraft": "0.57.0"},
                        },
                        assistant=True,
                        wasm=wasm,
                    )
                    linked.assert_called_with(root, binary, identity)
                    self.assertEqual(
                        manifest["validation"],
                        {
                            "adapter": "linked",
                            "guest": validation_manifest,
                            "no_sibling": True,
                        },
                    )
                    self.assertNotIn("validation_worker", manifest)
                    self.assertFalse((output / NAME).exists())
                    self.assertFalse((output / "validation-worker.json").exists())
                    self.assertTrue((output / "validation-guest.json").is_file())
                    self.assertEqual(
                        json.loads((output / "validation-acceptance.json").read_text()),
                        validation_proof,
                    )
                    self.assertEqual(
                        manifest["status"],
                        "experimental-integrated-preview"
                        if wasm
                        else "experimental-assistant-preview",
                    )
                    package_checksums.verify(output)

    def test_pinned_runtime_notice_bytes_and_rejections(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            runtime, revision, original = _notice_fixture(root)
            identity = {
                "runtime": {"revision": revision},
                "forge": {"revision": "c" * 40},
            }
            (runtime / "LICENSE").write_bytes(b"dirty working notice")
            notices, proof = _runtime_notices(root, identity)
            self.assertEqual(notices, original)
            self.assertEqual(proof["forge_license"], "UNKNOWN")
            self.assertFalse(proof["forge_redistribution_approved"])
            with self.assertRaisesRegex(ValueError, "Invalid immutable"):
                _runtime_notices(root, dict(identity, runtime={"revision": "HEAD"}))
            with self.assertRaisesRegex(ValueError, "pinned checkout"):
                _runtime_notices(root, dict(identity, runtime={"revision": "d" * 40}))
            with self.assertRaisesRegex(ValueError, "CBPF notice identity"):
                _runtime_notices(root, dict(identity, forge={"revision": "d" * 40}))

            _git(runtime, "rm", "LICENSES/Python-PSF.txt")
            _git(runtime, "commit", "-m", "Remove required notice")
            revision = _git(runtime, "rev-parse", "HEAD").strip()
            with self.assertRaisesRegex(ValueError, "Missing committed Runtime notice"):
                _runtime_notices(root, dict(identity, runtime={"revision": revision}))


def _git(root, *args):
    return subprocess.check_output(
        ["git", "-C", str(root), *args], text=True, stderr=subprocess.STDOUT
    )


def _notice_fixture(root):
    runtime = root / ".deps/forge-runtime"
    (runtime / "LICENSES").mkdir(parents=True)
    original = {
        "LICENSE": b"Runtime license\n",
        "RustPython-MIT.txt": b"RustPython license\r\n",
        "Python-PSF.txt": b"Python license\n",
        "source-status.json": json.dumps(
            {
                "schema": 1,
                "forge_dev": {
                    "revision": "c" * 40,
                    "license": "UNKNOWN",
                    "redistribution_approved": False,
                },
            }
        ).encode(),
    }
    _git(runtime, "init", "-q")
    _git(runtime, "config", "user.email", "fixture@example.invalid")
    _git(runtime, "config", "user.name", "Fixture")
    _git(runtime, "config", "core.autocrlf", "false")
    (runtime / "LICENSE").write_bytes(original["LICENSE"])
    for name, data in original.items():
        if name != "LICENSE":
            (runtime / "LICENSES" / name).write_bytes(data)
    _git(runtime, "add", ".")
    _git(runtime, "commit", "-m", "Pinned notices")
    return runtime, _git(runtime, "rev-parse", "HEAD").strip(), original
