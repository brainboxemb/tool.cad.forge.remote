"""The actual Assistant fixture must retain safe, bounded failure evidence."""

import json
import unittest
from unittest.mock import patch

from remote_qualification.desktop_controls import click_x11
from remote_qualification.incoming_mcp_ui import assistant_observation


class AssistantFailureObservationTests(unittest.TestCase):
    def test_only_bounded_target_and_viewport_observations_are_retained(self):
        secret = "never-record-this-credential"
        control = {
            "command": "ui.assistant_kind.endpoint",
            "enabled": True,
            "hovered": True,
            "viewport": "assistant-native",
            "rect": {"x": 1, "y": 2, "width": 3, "height": 4, "secret": secret},
            "source": secret,
        }
        state = {
            "frame": 4,
            "pointer_down": False,
            "pointer_pos": [11, 12],
            "pixels_per_point": 1.0,
            "assistant_native_input": {
                "pointer_down": True,
                "pointer_pos": [2, 3],
                "pixels_per_point": 1.25,
                "token": secret,
            },
            "controls": [dict(control, command="editor.set_source")]
            + [control] * 20,
            "incoming_mcp": {
                "assistant": {
                    "open": True,
                    "docked": False,
                    "add_open": True,
                    "scanning": False,
                    "profile_count": 1,
                    "chat": {"message": secret},
                },
                "dialog_open": False,
                "enabled": False,
                "credential": secret,
            },
            "source": secret,
            "communication": secret,
        }
        observation = assistant_observation(state, "ui.assistant_kind.endpoint")
        self.assertEqual(observation["frame"], 4)
        self.assertEqual(len(observation["controls"]), 8)
        self.assertEqual(observation["controls"][0]["viewport"], "assistant-native")
        self.assertTrue(observation["native_input"]["pointer_down"])
        self.assertFalse(observation["root_input"]["pointer_down"])
        self.assertNotIn(secret, json.dumps(observation))
        self.assertNotIn("editor.set_source", json.dumps(observation))

    def test_docked_observation_has_no_native_input(self):
        state = {
            "frame": 2,
            "controls": [],
            "incoming_mcp": {"assistant": {}},
        }
        observation = assistant_observation(state, None)
        self.assertIsNone(observation["native_input"])
        self.assertEqual(observation["controls"], [])

    def test_native_click_uses_native_scale_and_press_not_root_input(self):
        control = {
            "command": "ui.assistant_send",
            "enabled": True,
            "hovered": True,
            "viewport": "assistant-native",
            "rect": {"x": 10, "y": 20, "width": 40, "height": 10},
        }
        native = {"pointer_down": False, "pixels_per_point": 1.25}
        frames = iter(
            [
                {
                    "frame": 1,
                    "pixels_per_point": 1.0,
                    "assistant_native_input": native,
                },
                {"frame": 2, "controls": [dict(control, viewport=None)]},
                {"frame": 3, "controls": [control]},
                {"frame": 4, "assistant_native_input": native, "pointer_down": True},
                {"frame": 5, "assistant_native_input": native, "pointer_down": True},
                {
                    "frame": 6,
                    "assistant_native_input": dict(native, pointer_down=True),
                    "pointer_down": False,
                },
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
            click_x11(observe, "42", "ui.assistant_send", (30, 25), 10, native=True)
        self.assertEqual(
            events,
            [
                1,
                ["xdotool", "mousemove", "--window", "42", "38", "31"],
                2,
                3,
                4,
                ["xdotool", "mousedown", "1"],
                5,
                6,
                ["xdotool", "mouseup", "1"],
            ],
        )
