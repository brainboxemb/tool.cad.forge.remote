"""The actual Assistant fixture must retain safe, bounded failure evidence."""

import json
import unittest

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
