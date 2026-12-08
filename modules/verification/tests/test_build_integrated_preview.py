"""Independent integrated-package guards; no CAD or display required."""

import json
import tempfile
import unittest
from ctypes import wintypes
from pathlib import Path
from unittest.mock import patch

from buildctl.wasm_cad import (
    EDITOR_CASES,
    HISTORICAL_CASES,
    PROJECT_CASES,
    PUBLICATION_CASES,
    PUBLICATION_OUTCOMES,
    digest,
    verify_integrated_preview,
    verify_native_parity_results,
    verify_unified_historical_results,
)
from remote_qualification import flange_geometry, native_cases
from remote_qualification.desktop_controls import (
    click_x11,
    contains_point,
    physical_point,
    press_and_release,
    stable_center,
    wait_for_button_down,
    wait_for_hover,
)
from remote_qualification.wasm_editor import (
    project_observation,
    read_only_refresh_trace,
    run_input_observation,
    wait_for_connection,
    wait_for_run_ready,
)


def historical_evidence_fixture():
    outcomes = [
        "completed",
        "denied",
        "limit_exceeded",
        "guest_failed",
        "completed",
        "completed",
        "completed",
        "completed",
        "guest_failed",
        "denied",
        "completed",
        "completed",
        "denied",
    ]
    rows = []
    for index, status in enumerate(outcomes):
        dispatched, delivered = {
            "completed": (2, 2),
            "denied": (1, 0),
            "limit_exceeded": (2, 2),
            "guest_failed": (0, 0),
        }[status]
        native = {"published": False, "stage": {"cleanup_verified": True}}
        if status == "completed":
            native.update(saved_file_unchanged=True, reopen={"cleanup_verified": True})
        else:
            native["saved"] = False
        rows.append(
            {
                "name": HISTORICAL_CASES[index],
                "owner_rejection": "stale" if index in (4, 10) else None,
                "metrics": {
                    "status": status,
                    "dispatched": dispatched,
                    "delivered": delivered,
                    "attempted": 3 if index == 2 else dispatched,
                    "sink_failed": False,
                    "events_dropped": 0,
                },
                "native": native,
            }
        )
    return {"result": "passed", "historical_cases_abi": 4, "cases": rows}


def parity_evidence_fixture():
    rows = []
    for fixture in native_cases.parity_fixtures(flange_geometry.load_contract()):
        positive = "expected_volumes_mm3" in fixture
        native = {"published": False, "stage": {"cleanup_verified": True}}
        metrics = {
            "status": "completed" if positive else "guest_failed",
            "dispatched": 2 if positive else 0,
            "delivered": 2 if positive else 0,
            "sink_failed": False,
            "events_dropped": 0,
        }
        if positive:
            native.update(
                saved_file_unchanged=True,
                reopen={"cleanup_verified": True},
                geometry={
                    "body_count": 1,
                    "bodies": [{"name": "Box", "closed": True, "volume_mm3": 1000}],
                },
            )
            guest = {
                "ok": True,
                "native_calls": 1,
                "bodies": ["Box"],
                "volumes_mm3": [1000],
                "log": {"text": "hello from model"},
            }
        else:
            native["saved"] = False
            guest = {"diagnostic": {"code": fixture["expected_code"]}}
        rows.append(
            {
                "fixture": fixture,
                "native": native,
                "guest": guest,
                "metrics": metrics,
                "trace_dropped": 0,
                "published": False,
            }
        )
    return rows


class IntegratedPreviewTests(unittest.TestCase):
    def test_native_parity_evidence_requires_exact_sources_and_actual_outcomes(self):
        actual = {"native_parity_cases": parity_evidence_fixture()}
        self.assertEqual(
            verify_native_parity_results(actual), native_cases.NATIVE_PARITY_CASES
        )
        for path, value in (
            (("native_parity_cases",), []),
            (("native_parity_cases", 0, "fixture", "source"), "changed source"),
            (("native_parity_cases", 0, "native", "geometry", "body_count"), 0),
            (("native_parity_cases", 0, "guest", "volumes_mm3"), [999]),
            (("native_parity_cases", 0, "native", "reopen", "cleanup_verified"), False),
            (("native_parity_cases", 0, "published"), True),
            (("native_parity_cases", 1, "guest", "diagnostic", "code"), "wrong"),
            (("native_parity_cases", 2, "metrics", "delivered"), 1),
            (("native_parity_cases", 2, "native", "saved"), True),
        ):
            with self.subTest(path=path):
                evidence = {"native_parity_cases": parity_evidence_fixture()}
                target = evidence
                for key in path[:-1]:
                    target = target[key]
                target[path[-1]] = value
                with self.assertRaises(ValueError):
                    verify_native_parity_results(evidence)

    def test_unified_private_evidence_rejects_missing_or_changed_outcomes(self):
        verify_unified_historical_results(historical_evidence_fixture())
        for path, value in (
            (("historical_cases_abi",), 3),
            (("cases",), []),
            (("cases", 2, "metrics", "attempted"), 2),
            (("cases", 2, "metrics", "status"), "completed"),
            (("cases", 1, "metrics", "delivered"), 1),
            (("cases", 0, "native", "published"), True),
            (("cases", 0, "native", "reopen", "cleanup_verified"), False),
            (("cases", 0, "native", "saved_file_unchanged"), False),
            (("cases", 1, "native", "saved"), True),
            (("cases", 4, "owner_rejection"), None),
            (("cases", 5, "owner_rejection"), "unexpected"),
            (("cases", 9, "metrics", "events_dropped"), 1),
            (("cases", 10, "metrics", "sink_failed"), True),
        ):
            with self.subTest(path=path):
                evidence = historical_evidence_fixture()
                target = evidence
                for key in path[:-1]:
                    target = target[key]
                target[path[-1]] = value
                with self.assertRaises(ValueError):
                    verify_unified_historical_results(evidence)

    def test_exact_integrated_binary_guest_reports_and_platform(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            output = root / "build"
            output.mkdir()
            runtime = root / ".deps/forge-runtime"
            (runtime / "build").mkdir(parents=True)
            lock = runtime / "Cargo.lock"
            lock.write_bytes(b"fixture lock")
            guest = runtime / "build/forge_unified.wasm"
            guest.write_bytes(b"\0asm\1\0\0\0fixture guest")
            binary = root / "remote.exe"
            binary.write_bytes(b"fixture executable" + guest.read_bytes())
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
                    "abi": 4,
                },
                "lock_sha256": digest(lock),
            }
            (runtime / "build/unified-guest.json").write_text(json.dumps(embedded))
            (output / "validation-guest.json").write_text(
                json.dumps(
                    {
                        "schema": 2,
                        "guest": guest.name,
                        "identity": {
                            "runtime_revision": build["runtime"]["revision"],
                            "forge_revision": build["forge"]["revision"],
                            "forge_step": build["forge"]["step"],
                            "guest_sha256": digest(guest),
                        },
                        "lock_sha256": [digest(lock)],
                    }
                )
            )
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
                        "shared_runtime_reused": True,
                        "catalog": [
                            {"height_mm": 10, "read_only_refresh": True},
                            {"height_mm": 15, "read_only_refresh": True},
                        ],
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
            private = output / "wasm-cad-results.json"
            private.write_text(
                json.dumps(
                    dict(
                        historical_evidence_fixture(),
                        native_parity_cases=parity_evidence_fixture(),
                    )
                )
            )
            proof_file = output / "wasm-cad-verification.json"
            proof = {
                "historical_cases_abi": 4,
                "cases": HISTORICAL_CASES,
                "private_report_sha256": digest(private),
                "result": "passed",
                "integrated": True,
                "platform": "Windows",
                "build_identity": build,
                "editor_sha256": digest(binary),
                "editor_identity": expected,
                "project_cases": PROJECT_CASES,
                "native_parity_cases": native_cases.NATIVE_PARITY_CASES,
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
                    dict(proof, historical_cases_abi=3),
                    dict(proof, cases=[]),
                    dict(proof, private_report_sha256="wrong"),
                    dict(proof, result="failed"),
                    dict(proof, platform="Linux"),
                    dict(proof, editor_sha256="wrong"),
                    dict(proof, editor_identity={}),
                    dict(proof, project_cases=[]),
                    dict(proof, native_parity_cases=[]),
                    dict(proof, publication_cases=[]),
                    dict(proof, desktop_publication="not tested"),
                    dict(proof, editor_report_sha256="wrong"),
                ):
                    proof_file.write_text(json.dumps(bad))
                    with self.assertRaises(ValueError):
                        verify_integrated_preview(root, binary, build, "Windows")
                proof_file.write_text(json.dumps(proof))
                valid_editor = editor.read_text()
                missing = json.loads(valid_editor)
                missing["catalog"][1]["read_only_refresh"] = False
                editor.write_text(json.dumps(missing))
                proof_file.write_text(
                    json.dumps(dict(proof, editor_report_sha256=digest(editor)))
                )
                with self.assertRaisesRegex(ValueError, "read-only parameter refresh"):
                    verify_integrated_preview(root, binary, build, "Windows")
                editor.write_text(valid_editor)
                proof_file.write_text(json.dumps(proof))
                screenshot.write_bytes(b"changed")
                with self.assertRaises(ValueError):
                    verify_integrated_preview(root, binary, build, "Windows")
                screenshot.write_bytes(b"\x89PNG\r\n\x1a\nfixture")
                guest.write_bytes(b"changed guest")
                with self.assertRaises(ValueError):
                    verify_integrated_preview(root, binary, build, "Windows")


class LocalControlTests(unittest.TestCase):
    def test_run_input_history_is_bounded_and_excludes_unexpected_fields(self):
        secret = "not for diagnostics"
        observed = {
            "location": "toolbar",
            "phase": "response",
            "enabled": True,
            "hovered": True,
            "clicked": False,
            "pointer_down": True,
            "validation_busy": True,
            "validation_in_flight": False,
            "execution_busy": False,
            "pending_run_confirm": False,
            "source": secret,
        }
        rows = [
            {"frame": frame, "state": observed, "credential": secret}
            for frame in range(40)
        ]
        rows.append({"frame": 40, "state": dict(observed, clicked=secret)})
        result = run_input_observation(rows)
        self.assertEqual(len(result), 31)
        self.assertEqual(result[0]["frame"], 9)
        self.assertEqual(result[-1]["frame"], 39)
        self.assertNotIn(secret, json.dumps(result))
        self.assertTrue(result[-1]["state"]["pointer_down"])

    def test_run_waits_for_pending_validation_and_an_enabled_unique_control(self):
        control = {"command": "build.start", "enabled": True}
        frames = iter(
            [
                {"validation_busy": True, "controls": [control]},
                {
                    "validation_busy": True,
                    "controls": [dict(control, enabled=False)],
                },
                {"validation_busy": False, "controls": [control, control]},
                {
                    "validation_busy": False,
                    "controls": [dict(control, enabled=False)],
                },
                {
                    "frame": 10,
                    "validation_busy": False,
                    "validation": {"status": "invalid"},
                    "controls": [control],
                },
                {"frame": 10, "validation_busy": False, "controls": [control]},
                {
                    "frame": 11,
                    "validation_busy": False,
                    "validation": {"status": "invalid"},
                    "controls": [control],
                },
            ]
        )
        with patch("remote_qualification.wasm_editor.time.sleep"):
            observed = wait_for_run_ready(lambda _: next(frames))
        self.assertEqual(observed["validation"]["status"], "invalid")
        self.assertEqual(list(frames), [])

    def test_read_only_refresh_trace_rejects_stale_incomplete_or_mutating_trace(self):
        operations = [
            "initialize",
            "tools/list",
            "tools/call execute document.revision",
            "tools/call version",
            "tools/call execute parameters.list",
            "tools/call version",
            "tools/call execute document.revision",
        ]
        rows = []
        for i, operation in enumerate(operations, 1):
            base = {
                "scope": "Desktop",
                "session": 1,
                "id": i,
                "operation": operation,
            }
            rows.extend(
                [
                    dict(base, direction="TX attempt", status="pending"),
                    dict(base, direction="RX result", status="ok"),
                ]
            )
        state = {
            "communication": "Desktop MCP",
            "communication_timeline": {"rows": rows, "dropped": 0},
        }
        self.assertTrue(read_only_refresh_trace(state))
        for bad in (
            rows[:-1],
            rows + [dict(rows[0], operation="tools/call execute solid.box")],
            [dict(row, scope="Staging") for row in rows],
            [dict(row, status="error") for row in rows],
        ):
            self.assertFalse(
                read_only_refresh_trace(
                    dict(state, communication_timeline={"rows": bad, "dropped": 0})
                )
            )
        self.assertFalse(
            read_only_refresh_trace(dict(state, communication="run.started"))
        )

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

    def test_hover_requires_observed_boolean_metadata(self):
        for invalid in ({}, {"hovered": 1}, {"hovered": "true"}):
            with self.subTest(invalid=invalid):
                control = {
                    "command": "ui.tools_menu",
                    "enabled": True,
                    "rect": {"x": 10, "y": 10, "width": 20, "height": 20},
                    **invalid,
                }

                def state(_method):
                    return {"frame": 2, "controls": [control]}

                with self.assertRaisesRegex(
                    AssertionError, "Missing boolean hover observation"
                ):
                    wait_for_hover(state, "ui.tools_menu", (20, 20), 1)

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

    def test_x11_click_observes_hover_and_press_before_release(self):
        control = {
            "command": "build.start",
            "enabled": True,
            "hovered": True,
            "rect": {"x": 10, "y": 20, "width": 40, "height": 10},
        }
        frames = iter(
            [
                {"frame": 1, "pixels_per_point": 1.0},
                {"frame": 2, "controls": [control]},
                {"frame": 3, "pointer_down": False, "pixels_per_point": 1.0},
                {"frame": 4, "pointer_down": False},
                {"frame": 5, "pointer_down": True},
            ]
        )
        events = []

        def observe(_):
            state = next(frames)
            events.append(state["frame"])
            return state

        with (
            patch("remote_qualification.desktop_controls.time.sleep"),
            patch(
                "remote_qualification.desktop_controls.subprocess.run",
                side_effect=lambda command, **_: events.append(command),
            ),
            patch(
                "remote_qualification.desktop_controls.subprocess.check_output",
                return_value="42\n",
            ),
        ):
            click_x11(observe, "42", "build.start", (30, 25), 10)
        self.assertEqual(
            events,
            [
                1,
                ["xdotool", "mousemove", "--window", "42", "30", "25"],
                2,
                3,
                ["xdotool", "mousedown", "1"],
                4,
                5,
                ["xdotool", "mouseup", "1"],
            ],
        )

    def test_native_viewport_press_does_not_use_root_pointer(self):
        frames = iter(
            [
                {"frame": 4, "assistant_native_input": {"pointer_down": True}},
                {
                    "frame": 5,
                    "pointer_down": True,
                    "assistant_native_input": {"pointer_down": False},
                },
                {"frame": 6, "pointer_down": True, "assistant_native_input": None},
                {
                    "frame": 7,
                    "pointer_down": False,
                    "assistant_native_input": {"pointer_down": True},
                },
            ]
        )
        with patch("remote_qualification.desktop_controls.time.sleep"):
            wait_for_button_down(lambda _: next(frames), 4, native=True)
        self.assertEqual(list(frames), [])

    def test_native_hover_requires_the_actual_native_viewport(self):
        control = {
            "command": "ui.assistant_send",
            "enabled": True,
            "hovered": True,
            "rect": {"x": 10, "y": 20, "width": 40, "height": 10},
        }
        frames = iter(
            [
                {"frame": 2, "controls": [control]},
                {
                    "frame": 3,
                    "controls": [dict(control, viewport="assistant-native")],
                },
            ]
        )
        with patch("remote_qualification.desktop_controls.time.sleep"):
            wait_for_hover(
                lambda _: next(frames), "ui.assistant_send", (30, 25), 1, native=True
            )
        self.assertEqual(list(frames), [])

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

    def test_parameter_refresh_failure_retains_actual_hover_metadata(self):
        control = {
            "command": "ui.parameter_refresh",
            "enabled": True,
            "hovered": False,
            "rect": {"x": 8, "y": 518, "width": 155, "height": 23},
        }
        state = {
            "frame": 4,
            "project": {},
            "explorer": {},
            "file_busy": False,
            "output_tab": "parameters",
            "controls": [control],
        }
        self.assertEqual(project_observation(state)["controls"], [control])
        control["hovered"] = True
        self.assertEqual(project_observation(state)["controls"], [control])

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
