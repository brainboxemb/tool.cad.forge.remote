"""Independent integrated-package guards; no CAD or display required."""

import json
import tempfile
import unittest
from ctypes import wintypes
from pathlib import Path
from unittest.mock import patch

from buildctl.wasm_cad import (
    EDITOR_CASES,
    PROJECT_CASES,
    PUBLICATION_CASES,
    PUBLICATION_OUTCOMES,
    digest,
    verify_integrated_preview,
)
from remote_qualification.desktop_controls import (
    contains_point,
    physical_point,
    press_and_release,
    stable_center,
    wait_for_button_down,
    wait_for_hover,
)
from remote_qualification.wasm_editor import (
    create_project_fixture,
    project_observation,
    qualify_project_controls,
    wait_for_connection,
)


class IntegratedPreviewTests(unittest.TestCase):
    def test_exact_integrated_binary_guest_reports_and_platform(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            output = root / "build"
            output.mkdir()
            runtime = root / ".deps/forge-runtime"
            (runtime / "build").mkdir(parents=True)
            lock = runtime / "Cargo.lock"
            lock.write_bytes(b"fixture lock")
            guest = runtime / "build/forge_execution.wasm"
            guest.write_bytes(b"fixture guest")
            binary = root / "remote.exe"
            binary.write_bytes(b"fixture executable")
            build = {
                "remote_commit": "a" * 40,
                "runtime": {"revision": "b" * 40},
                "forge": {"revision": "c" * 40, "step": "step0110"},
            }
            embedded = {
                "schema": 1,
                "guest": guest.name,
                "identity": {
                    "runtime_revision": build["runtime"]["revision"],
                    "forge_revision": build["forge"]["revision"],
                    "sha256": digest(guest),
                    "abi": 3,
                },
                "lock_sha256": digest(lock),
            }
            (runtime / "build/execution-guest.json").write_text(json.dumps(embedded))
            (output / "build-identity.json").write_text(json.dumps(build))
            expected = dict(embedded, forge_step=build["forge"]["step"])
            publication = output / "wasm-publication-results.json"
            publication.write_text(
                json.dumps(
                    {
                        "result": "passed",
                        "cases": [
                            {
                                "case": case,
                                "published": published,
                                "original_preserved": True,
                            }
                            for case, published in zip(
                                PUBLICATION_CASES, PUBLICATION_OUTCOMES, strict=True
                            )
                        ],
                    }
                )
            )
            editor = output / "wasm-editor-results.json"
            editor.write_text(
                json.dumps(
                    {
                        "result": "passed",
                        "cases": EDITOR_CASES,
                        "project_ui": {
                            "settings_loaded": True,
                            "explorer_loaded": True,
                            "validation_requested": True,
                        },
                    }
                )
            )
            screenshot = output / "wasm-editor.png"
            screenshot.write_bytes(b"\x89PNG\r\n\x1a\nfixture")
            proof_file = output / "wasm-cad-verification.json"
            proof = {
                "result": "passed",
                "integrated": True,
                "platform": "Windows",
                "build_identity": build,
                "editor_sha256": digest(binary),
                "editor_identity": expected,
                "project_cases": PROJECT_CASES,
                "publication_cases": PUBLICATION_CASES,
                "publication_report_sha256": digest(publication),
                "editor_report_sha256": digest(editor),
                "editor_screenshot_sha256": digest(screenshot),
            }
            with patch(
                "buildctl.wasm_cad.subprocess.check_output",
                return_value=json.dumps(expected).encode(),
            ):
                proof_file.write_text(json.dumps(proof))
                self.assertEqual(
                    verify_integrated_preview(root, binary, build, "Windows"), proof
                )
                for bad in (
                    dict(proof, integrated=False),
                    dict(proof, result="failed"),
                    dict(proof, platform="Linux"),
                    dict(proof, editor_sha256="wrong"),
                    dict(proof, editor_identity={}),
                    dict(proof, project_cases=[]),
                    dict(proof, publication_cases=[]),
                    dict(proof, desktop_publication="not tested"),
                    dict(proof, editor_report_sha256="wrong"),
                ):
                    proof_file.write_text(json.dumps(bad))
                    with self.assertRaises(ValueError):
                        verify_integrated_preview(root, binary, build, "Windows")
                proof_file.write_text(json.dumps(proof))
                screenshot.write_bytes(b"changed")
                with self.assertRaises(ValueError):
                    verify_integrated_preview(root, binary, build, "Windows")
                screenshot.write_bytes(b"\x89PNG\r\n\x1a\nfixture")
                guest.write_bytes(b"changed guest")
                with self.assertRaises(ValueError):
                    verify_integrated_preview(root, binary, build, "Windows")


class LocalControlTests(unittest.TestCase):
    def test_shared_project_fixture_and_local_control_sequence(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            entry, helper, entry_bytes, helper_bytes = create_project_fixture(root)
            self.assertEqual(entry.read_bytes(), entry_bytes)
            self.assertEqual(helper.read_bytes(), helper_bytes)
            self.assertEqual(
                (root / "proj.yml").read_text(encoding="utf-8"),
                "schema: 1\nentry: model.py\nimport_paths: [.]\n",
            )
            state = {
                "project": {
                    "visible": False,
                    "loaded": False,
                    "busy": False,
                    "dirty": False,
                    "error": False,
                    "path_count": 1,
                },
                "explorer": {"visible": False, "loaded": False, "busy": False},
            }
            events = []

            def rpc(method, params=None):
                events.append(method)
                if method == "editor.open":
                    self.assertEqual(params, {"path": "model.py"})
                    return {}
                if method == "editor.get_source":
                    return {"source": entry_bytes.decode()}
                self.assertEqual(method, "ui.state")
                return state

            def click(name):
                events.append(name)
                if name == "ui.project_settings":
                    state["project"].update(visible=True, loaded=True)
                    state["explorer"].update(visible=True, loaded=True)
                else:
                    self.assertEqual(name, "ui.project_close")
                    state["project"]["visible"] = False

            qualify_project_controls(rpc, click, entry, entry_bytes)
            self.assertEqual(
                events,
                [
                    "editor.open",
                    "editor.get_source",
                    "ui.project_settings",
                    "ui.state",
                    "ui.state",
                    "ui.project_close",
                    "ui.state",
                ],
            )
            self.assertEqual(entry.read_bytes(), entry_bytes)
            self.assertEqual(helper.read_bytes(), helper_bytes)

    def test_project_controls_reject_wrong_entry_before_click(self):
        def rpc(method, params=None):
            if method == "editor.open":
                return {}
            self.assertEqual(method, "editor.get_source")
            return {"source": "wrong entry"}

        def click(name):
            self.fail(f"Unexpected physical click: {name}")

        with self.assertRaises(AssertionError):
            qualify_project_controls(rpc, click, Path("model.py"), b"expected")

    def test_project_controls_never_close_failed_project_load(self):
        controls = []

        def rpc(method, params=None):
            if method == "editor.open":
                return {}
            if method == "editor.get_source":
                return {"source": "entry"}
            self.assertEqual(method, "ui.state")
            return {
                "project": {
                    "visible": True,
                    "loaded": True,
                    "busy": False,
                    "dirty": False,
                    "error": True,
                    "path_count": 1,
                }
            }

        with (
            patch(
                "remote_qualification.wasm_editor.time.monotonic",
                side_effect=[0, 0, 60],
            ),
            patch("remote_qualification.wasm_editor.time.sleep"),
        ):
            with self.assertRaisesRegex(TimeoutError, "loaded project settings"):
                qualify_project_controls(
                    rpc, controls.append, Path("model.py"), b"entry"
                )
        self.assertEqual(controls, ["ui.project_settings"])

    def test_exact_connection_rejects_stale_binding_and_waits_for_editor(self):
        expected = {"document_id": "original", "revision": "7"}
        exact = {"state": "connected", "mode": "wasm-preview", "document": expected}
        states = iter(
            [
                dict(exact, document={"document_id": "old", "revision": "7"}),
                dict(exact, document={"document_id": "original", "revision": "6"}),
                dict(exact, state="busy", document=None),
                exact,
                exact,
            ]
        )
        enabled = iter([False, True])
        seen = []

        def rpc(method):
            seen.append(method)
            if method == "connection.status":
                return next(states)
            self.assertEqual(method, "app.commands")
            return [{"id": "editor.set_source", "enabled": next(enabled)}]

        with patch("remote_qualification.wasm_editor.time.sleep"):
            self.assertEqual(wait_for_connection(rpc, expected), exact)
        self.assertEqual(
            seen,
            ["connection.status"] * 4
            + ["app.commands", "connection.status", "app.commands"],
        )

    def test_exact_connection_rejects_wrong_execution_mode(self):
        expected = {"document_id": "original", "revision": "7"}

        def rpc(method):
            self.assertEqual(method, "connection.status")
            return {"state": "connected", "mode": "native", "document": expected}

        with self.assertRaises(AssertionError):
            wait_for_connection(rpc, expected)

    def test_exact_connection_timeout(self):
        with (
            patch(
                "remote_qualification.wasm_editor.time.monotonic",
                side_effect=[0, 0, 1],
            ),
            patch("remote_qualification.wasm_editor.time.sleep"),
        ):
            with self.assertRaisesRegex(TimeoutError, "exact CAD connection"):
                wait_for_connection(
                    lambda _: {"state": "busy"},
                    {"document_id": "original", "revision": "7"},
                    1,
                )

    def test_hover_requires_fresh_frame_exact_enabled_target(self):
        rect = {"x": 10, "y": 20, "width": 40, "height": 10}
        control = {
            "command": "ui.project_settings",
            "enabled": True,
            "hovered": True,
            "rect": rect,
        }
        frames = [
            {"frame": 3, "controls": [control]},
            {"frame": 4, "controls": [dict(control, hovered=False)]},
            {"frame": 5, "controls": [dict(control, enabled=False)]},
            {"frame": 6, "controls": [dict(control, rect=dict(rect, x=20))]},
            {"frame": 7, "controls": [control, control]},
            {"frame": 8, "controls": [control]},
        ]
        seen = []

        def state(_):
            value = frames[len(seen)]
            seen.append(value["frame"])
            return value

        with patch("remote_qualification.desktop_controls.time.sleep"):
            wait_for_hover(state, "ui.project_settings", (30, 25), 3)
        self.assertEqual(seen, [3, 4, 5, 6, 7, 8])

    def test_effective_scale_and_native_work_area_boundaries(self):
        self.assertEqual(physical_point(277.328125, 686.5, 1.0), (277, 686))
        self.assertEqual(physical_point(20, 40, 1.25), (25, 50))
        self.assertEqual(physical_point(20, 40, 1.5), (30, 60))
        for scale in (0, -1, float("nan"), float("inf")):
            with self.assertRaises(ValueError):
                physical_point(20, 40, scale)
        work = wintypes.RECT(-1024, 0, 0, 728)
        self.assertTrue(contains_point(work, wintypes.POINT(-1, 727)))
        self.assertFalse(contains_point(work, wintypes.POINT(0, 727)))
        self.assertFalse(contains_point(work, wintypes.POINT(-1, 728)))

    def test_primary_down_requires_a_new_frame_and_observed_press(self):
        frames = iter(
            [
                {"frame": 4, "pointer_down": True},
                {"frame": 5, "pointer_down": False},
                {"frame": 6, "pointer_down": True},
            ]
        )
        with patch("remote_qualification.desktop_controls.time.sleep"):
            wait_for_button_down(lambda _: next(frames), 4)
        self.assertEqual(list(frames), [])

    def test_physical_press_acknowledgement_precedes_release(self):
        events = []
        press_and_release(events.append, lambda: events.append("observed"))
        self.assertEqual(events, [0x0002, "observed", 0x0004])

    def test_physical_release_even_when_acknowledgement_fails(self):
        events = []

        def timeout():
            raise TimeoutError("no press observed")

        with self.assertRaises(TimeoutError):
            press_and_release(events.append, timeout)
        self.assertEqual(events, [0x0002, 0x0004])

    def test_project_failure_observation_excludes_source_and_payloads(self):
        state = {
            "frame": 4,
            "project": {"visible": True, "busy": True},
            "explorer": {"loaded": False},
            "file_busy": False,
            "output_tab": "output",
            "source": "not for diagnostics",
            "communication": "not for diagnostics",
            "controls": [
                {
                    "command": "ui.project_settings",
                    "enabled": True,
                    "hovered": True,
                    "rect": {},
                    "source": "not for diagnostics",
                },
                {"command": "editor.set_source", "enabled": True},
            ],
        }
        result = project_observation(state)
        self.assertEqual(len(result["controls"]), 1)
        self.assertNotIn("not for diagnostics", json.dumps(result))
        self.assertTrue(result["project"]["busy"])

    def test_stable_center_requires_one_enabled_target_on_distinct_frames(self):
        rect = {"x": 10, "y": 20, "width": 40, "height": 10}
        control = {"command": "build.start", "enabled": True, "rect": rect}
        frames = [
            {"frame": 1, "controls": [dict(control, enabled=False)]},
            {"frame": 2, "controls": [control, control]},
            {"frame": 3, "controls": [control]},
            {"frame": 3, "controls": [control]},
            {"frame": 4, "controls": [control]},
        ]
        seen = []

        def state(_):
            value = frames[len(seen)]
            seen.append(value["frame"])
            return value

        with patch("remote_qualification.desktop_controls.time.sleep"):
            self.assertEqual(stable_center(state, "build.start"), (30, 25))
        self.assertEqual(seen, [1, 2, 3, 3, 4])


if __name__ == "__main__":
    unittest.main()
