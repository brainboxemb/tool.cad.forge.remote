"""Packaging guard tests without running a CAD engine or compiling a binary."""

import hashlib
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from buildctl import package_checksums
from buildctl.preview import REQUIRED_ASSISTANT_CASES, package, verify_assistant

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
            (root / "build").mkdir()
            identity = {
                "remote_commit": "a" * 40,
                "runtime": {"revision": "b" * 40},
                "archive_id": "example-dev-build",
            }
            (root / "build/build-identity.json").write_text(json.dumps(identity))
            with patch(
                "buildctl.preview.subprocess.check_output",
                side_effect=["a" * 40, json.dumps(identity)],
            ):
                manifest = package(
                    root,
                    binary,
                    {
                        "shared_runtime": {"revision": "b" * 40},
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
            self.assertTrue((output / "manifest.json").is_file())
            package_checksums.verify(output)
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
