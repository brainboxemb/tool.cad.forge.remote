import unittest

from remote_qualification.staging_host_probe import (
    decode_frames,
    payload,
    request,
    verify_box,
)


class StagingHostProbeTests(unittest.TestCase):
    def test_response_inventory_and_duplicate_denial(self):
        message = request(1, "initialize", {})
        raw = b'{"jsonrpc":"2.0","id":1,"result":{}}\n'
        replies, frames, notifications = decode_frames(raw, [message])
        self.assertEqual(replies, {1: {}})
        self.assertEqual(frames[0]["bytes"], len(raw))
        self.assertEqual(notifications, [])
        for bad in (
            raw + raw,
            raw.rstrip(),
            b'{"jsonrpc":"2.0","id":1,"id":1,"result":{}}\n',
            b'{"jsonrpc":"2.0","id":2,"result":{}}\n',
        ):
            with self.assertRaises(ValueError):
                decode_frames(bad, [message])

    def test_payload_and_box(self):
        self.assertEqual(payload({"structuredContent": {"result": {"x": 1}}}), {"x": 1})
        with self.assertRaises(ValueError):
            payload({"isError": True})
        body = {
            "name": "FixtureBody",
            "closed": True,
            "volume_mm3": 24000,
            "bbox": {"min": [-30, -20, -5], "max": [30, 20, 5]},
        }
        self.assertEqual(
            verify_box({"body_count": 1, "bodies": [body]})["volume_mm3"], 24000
        )
        with self.assertRaises(AssertionError):
            verify_box({"body_count": 1, "bodies": [dict(body, volume_mm3=1)]})
