"""Echo diagnostics without losing the primary UTF-8 build log."""

import sys
from typing import TextIO


def echo(text: str, stream: TextIO | None = None) -> None:
    """Escape characters unsupported by a console, and tolerate closed output."""
    stream = sys.stdout if stream is None else stream
    try:
        try:
            stream.write(text)
        except UnicodeEncodeError:
            encoding = stream.encoding or "utf-8"
            stream.write(
                text.encode(encoding, errors="backslashreplace").decode(encoding)
            )
        stream.flush()
    except OSError:
        # A detached console must not interrupt subprocess pipe drainage.
        pass
