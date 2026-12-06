"""Independent raw HTTP/1 checks against the actual opt-in local MCP listener.

Do not print raw headers, responses, socket buffers or credentials.
"""

from collections.abc import Callable
import contextlib
import json
import socket
import time


def qualify(endpoint: tuple[int, str], case: Callable[[str], None]) -> None:
    """Exercise the HTTP protocol validation and negative MCP cases."""
    port, credential = endpoint
    payload = json.dumps(
        {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "parser-canary", "version": "1"},
            },
        }
    ).encode()
    common = [
        f"Host: 127.0.0.1:{port}",
        f"Authorization: {credential}",
        "Accept: application/json, text/event-stream",
        "Content-Type: application/json",
    ]

    def connect():
        return socket.create_connection(("127.0.0.1", port), timeout=7)

    def request(headers, body=payload, path="/mcp", method="POST"):
        return (
            "\r\n".join([f"{method} {path} HTTP/1.1", *headers, "", ""]).encode("ascii")
            + body
        )

    def receive(sock):
        result = bytearray()
        while len(result) <= 256 * 1024:
            try:
                chunk = sock.recv(8192)
            except ConnectionResetError:
                break
            if not chunk:
                break
            result.extend(chunk)
        if len(result) > 256 * 1024:
            raise AssertionError("Unexpected response size")
        return bytes(result)

    def status(response):
        first = response.partition(b"\r\n")[0].split(b" ")
        return int(first[1]) if len(first) >= 2 and first[0].startswith(b"HTTP/") else 0

    def exchange(data):
        with connect() as sock:
            try:
                sock.sendall(data)
            except (BrokenPipeError, ConnectionResetError):
                return b""
            return receive(sock)

    length = f"Content-Length: {len(payload)}"
    for name, headers, body, path, allowed in [
        (
            "duplicate-authorization",
            common + [common[1], length],
            payload,
            "/mcp",
            {400, 401},
        ),
        ("duplicate-host", common + [common[0], length], payload, "/mcp", {400, 403}),
        (
            "conflicting-length",
            common + [length, "Content-Length: 1"],
            payload,
            "/mcp",
            {0, 400},
        ),
        (
            "chunked-body",
            common + ["Transfer-Encoding: chunked"],
            b"0\r\n\r\n",
            "/mcp",
            {400},
        ),
        ("wrong-path", common + [length], payload, "/mcp?unexpected=1", {400, 404}),
        (
            "too-many-headers",
            common + [length] + [f"X-Test-{n}: x" for n in range(70)],
            payload,
            "/mcp",
            {0, 400, 431},
        ),
        (
            "oversize-header",
            common + [length, "X-Test: " + "x" * 9000],
            payload,
            "/mcp",
            {0, 400, 431},
        ),
    ]:
        observed = status(exchange(request(headers, body, path)))
        assert observed in allowed, (name, observed)
        case("parser-" + name)

    # A slow header is bounded before any SDK dispatch.
    with connect() as sock:
        started = time.monotonic()
        sock.sendall(b"POST /mcp HTTP/1.1\r\n")
        response = receive(sock)
        elapsed = time.monotonic() - started
        assert status(response) in {0, 408}, "header deadline status"
        assert 1.5 <= elapsed <= 6.5, "header deadline duration"
    case("parser-header-deadline")

    # A valid authenticated header with an incomplete body must not enter the SDK.
    with connect() as sock:
        started = time.monotonic()
        sock.sendall(request(common + [length], payload[:1]))
        response = receive(sock)
        elapsed = time.monotonic() - started
        assert status(response) == 408, "body deadline status"
        assert 1.5 <= elapsed <= 6.5, "body deadline duration"
    case("parser-body-deadline")

    # Four accepted connections consume the slots; an additional one is refused.
    with contextlib.ExitStack() as stack:
        occupied = [stack.enter_context(connect()) for _ in range(4)]
        for sock in occupied:
            sock.sendall(b"POST /mcp HTTP/1.1\r\n")
        time.sleep(0.2)
        started = time.monotonic()
        refused = exchange(request(common + [length]))
        assert status(refused) == 0, "connection limit admitted extra request"
        assert time.monotonic() - started < 2, (
            "connection limit did not promptly refuse"
        )
    # Confirm the service recovers and still authenticates after the denials.
    deadline = time.monotonic() + 5
    while True:
        response = exchange(request(common + [length]))
        if status(response) == 200:
            break
        assert time.monotonic() < deadline, "listener did not recover"
        time.sleep(0.1)
    case("parser-connection-limit-and-recovery")

    response = exchange(request(common + [length]) * 2)
    assert status(response) == 200, "first pipeline response"
    assert response.count(b"HTTP/1.1 ") == 1, "unexpected second keepalive response"
    case("parser-no-keepalive")
