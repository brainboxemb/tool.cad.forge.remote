"""Regression coverage for Windows legacy console and UTF-8 logging."""

import io
import unittest

from buildctl.console import echo


class ConsoleTests(unittest.TestCase):
    def test_cp1252_does_not_hide_diagnostics(self):
        raw = io.BytesIO()
        out = io.TextIOWrapper(raw, encoding="cp1252", newline="\n")
        echo("failure: α �\n", out)
        self.assertEqual(raw.getvalue().decode("cp1252"), "failure: \\u03b1 \\ufffd\n")
        echo("next line\n", out)
        self.assertTrue(raw.getvalue().endswith(b"next line\n"))

    def test_utf8_is_preserved(self):
        raw = io.BytesIO()
        out = io.TextIOWrapper(raw, encoding="utf-8", newline="\n")
        echo("failure: α �\n", out)
        self.assertEqual(raw.getvalue().decode("utf-8"), "failure: α �\n")

    def test_closed_pipe_is_nonfatal(self):
        class Closed:
            def write(self, text):
                raise BrokenPipeError()

        echo("diagnostic", Closed())
