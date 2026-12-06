"""Trusted fixed SolidCraft protocol observation, not a production sandbox adapter."""

import hashlib
import json
import math
import os
import subprocess
import tempfile
import threading
import time
from pathlib import Path

from buildctl.solidcraft_host import CONFIG, executable

# Observation-only caps. Tool catalogue may exceed the proposed callback frame
# budget; do not silently promote these caps into a product transport policy.
MAX_INPUT = 16 * 1024
MAX_OUTPUT = 8 * 1024 * 1024
MAX_STDERR = 64 * 1024
TIMEOUT = 45
BODY = "FixtureBody"


def request(ident: int, method: str, params: dict) -> dict:
    """Construct a JSON-RPC request with the specified identity and parameters."""
    return {"jsonrpc": "2.0", "id": ident, "method": method, "params": params}


def initialize() -> list[dict]:
    """Construct the fixed host initialization sequence."""
    return [
        request(
            1,
            "initialize",
            {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "staging-observation", "version": "1"},
            },
        ),
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
    ]


def execute(ident: int, command: str, params: dict) -> dict:
    """Construct a tool execution request for the staged host."""
    return request(
        ident,
        "tools/call",
        {"name": "execute", "arguments": {"command": command, "params": params}},
    )


def observe(
    cli: Path, root: Path, messages: list[dict], design: Path | None = None
) -> tuple[dict, dict]:
    """Bound a fixed direct-child observation, not a general-purpose transport."""
    data = b"".join(
        (json.dumps(m, separators=(",", ":")) + "\n").encode() for m in messages
    )
    if len(data) > MAX_INPUT:
        raise ValueError("Fixed probe input quota")
    args = [
        str(cli),
        "mcp",
        "--headless",
        "--structured",
        "--all-tools",
        "--allow-path",
        str(root),
    ]
    if design is not None:
        args += ["--in", str(design)]
    env = dict(os.environ)
    env.pop("FORGE_REMOTE_CONTROL_TOKEN", None)
    started = time.monotonic()
    proc = subprocess.Popen(
        args,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=env,
    )
    failed = threading.Event()
    streams = {"stdout": bytearray(), "stderr": bytearray()}
    failures = []

    def drain(name, pipe, cap):
        try:
            while chunk := pipe.read(8192):
                if len(streams[name]) + len(chunk) > cap:
                    failures.append(name + " quota")
                    failed.set()
                    return
                streams[name].extend(chunk)
        except OSError:
            failures.append(name + " read")
            failed.set()

    def write():
        try:
            with proc.stdin:
                proc.stdin.write(data)
                proc.stdin.flush()
        except OSError:
            failures.append("stdin write")
            failed.set()

    threads = [
        threading.Thread(
            target=drain, args=("stdout", proc.stdout, MAX_OUTPUT), daemon=True
        ),
        threading.Thread(
            target=drain, args=("stderr", proc.stderr, MAX_STDERR), daemon=True
        ),
        threading.Thread(target=write, daemon=True),
    ]
    for thread in threads:
        thread.start()
    try:
        deadline = started + TIMEOUT
        while proc.poll() is None or any(t.is_alive() for t in threads):
            if failed.is_set() or time.monotonic() >= deadline:
                raise RuntimeError("Fixed host observation failed or timed out")
            time.sleep(0.01)
        if proc.returncode != 0 or failed.is_set():
            raise RuntimeError("Fixed host observation child failed")
    finally:
        if proc.poll() is None:
            proc.kill()
        proc.wait(timeout=3)
        for thread in threads:
            thread.join(timeout=1)
        if any(t.is_alive() for t in threads):
            raise RuntimeError("Direct-child observation cleanup unconfirmed")
        proc.stdout.close()
        proc.stderr.close()
    if failures:
        raise RuntimeError("Fixed host observation I/O failure")
    replies, frames, notifications = decode_frames(bytes(streams["stdout"]), messages)
    return replies, {
        "elapsed_ms": round((time.monotonic() - started) * 1000),
        "input_bytes": len(data),
        "stdout_bytes": len(streams["stdout"]),
        "stderr_bytes": len(streams["stderr"]),
        "frames": frames,
        "notification_methods": notifications,
    }


def unique(pairs: list[tuple[str, object]]) -> dict:
    """Decode object pairs and reject duplicate keys."""
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("Duplicate response key")
        result[key] = value
    return result


def decode_frames(raw: bytes, messages: list[dict]) -> tuple[dict, list, list]:
    """Decode and validate the bounded JSON-RPC response frames."""
    ids = {m["id"] for m in messages if "id" in m}
    if not raw.endswith(b"\n"):
        raise ValueError("Incomplete host response")
    replies, frames, notifications = {}, [], []
    for line in raw.splitlines(keepends=True):
        if not line.strip():
            raise ValueError("Unexpected empty response frame")
        obj = json.loads(line, object_pairs_hook=unique)
        if not isinstance(obj, dict) or obj.get("jsonrpc") != "2.0":
            raise ValueError("Invalid host response envelope")
        row = {"bytes": len(line), "keys": sorted(obj)}
        if "id" not in obj:
            method = obj.get("method")
            if not isinstance(method, str) or len(method) > 128:
                raise ValueError("Unexpected host notification")
            notifications.append(method)
            row["notification"] = method
        else:
            ident = obj["id"]
            if type(ident) is not int or ident not in ids or ident in replies:
                raise ValueError("Unexpected or duplicate host response ID")
            if "error" in obj or not isinstance(obj.get("result"), dict):
                raise ValueError("Host returned an error or non-object result")
            result = obj["result"]
            replies[ident] = result
            row["id"] = ident
            row["result_keys"] = sorted(result)
            if isinstance(result.get("structuredContent"), dict):
                row["structured_keys"] = sorted(result["structuredContent"])
            if isinstance(result.get("content"), list):
                row["content_items"] = len(result["content"])
            row["tool_error"] = result.get("isError", False)
        frames.append(row)
    if set(replies) != ids:
        raise ValueError("Missing host reply")
    return replies, frames, notifications


def payload(reply: dict) -> dict:
    """Extract the successful execution result from a host reply."""
    if reply.get("isError", False) is not False:
        raise ValueError("Host tool error")
    if "structuredContent" in reply:
        result = reply["structuredContent"]
        value = result.get("result", result)
    else:
        content = reply.get("content", [])
        if len(content) != 1 or content[0].get("type") != "text":
            raise ValueError("Unsupported host response payload")
        value = json.loads(content[0]["text"], object_pairs_hook=unique)
    if not isinstance(value, dict) or value.get("error") is not None:
        raise ValueError("Native command error")
    return value


def verify_box(measured: dict) -> dict:
    """Verify independent measurements for the reference box."""
    assert measured["body_count"] == 1 and len(measured["bodies"]) == 1
    body = measured["bodies"][0]
    assert body["name"] == BODY and body["closed"] is True
    assert math.isclose(body["volume_mm3"], 24000, rel_tol=0, abs_tol=0.001)
    for actual, expected in (
        (body["bbox"]["min"], [-30, -20, -5]),
        (body["bbox"]["max"], [30, 20, 5]),
    ):
        assert len(actual) == 3 and all(
            math.isclose(a, b, abs_tol=1e-6) for a, b in zip(actual, expected)
        )
    return {
        "name": body["name"],
        "volume_mm3": body["volume_mm3"],
        "closed": body["closed"],
        "bbox": body["bbox"],
    }


def main() -> None:
    """Run the direct-child staged host qualification."""
    cli = executable(Path(".host"), "solidcraft-cli")
    with tempfile.TemporaryDirectory(prefix="forge-staging-observe-") as name:
        root = Path(name).resolve()
        target = root / "fixed-box.sc"
        messages = initialize() + [
            request(2, "tools/list", {}),
            execute(
                3,
                "solid.box",
                {
                    "length": 60,
                    "width": 40,
                    "height": 10,
                    "corner": [-30, -20, -5],
                    "body_name": BODY,
                    "operation": "new",
                },
            ),
            execute(4, "inspect.measure", {}),
            request(
                5,
                "tools/call",
                {
                    "name": "save",
                    "arguments": {"path": str(target), "overwrite": False},
                },
            ),
        ]
        replies, stage = observe(cli, root, messages)
        assert replies[1]["protocolVersion"] == "2025-06-18"
        tools = replies[2]["tools"]
        assert isinstance(tools, list)
        names = [tool["name"] for tool in tools]
        assert len(names) == len(set(names)) and {"execute", "save"} <= set(names)
        stage["tool_count"] = len(names)
        box = payload(replies[3])
        assert box["created_bodies"] == [BODY]
        stage["box_payload_keys"] = sorted(box)
        measured = payload(replies[4])
        stage["measure_payload_keys"] = sorted(measured)
        stage["geometry"] = verify_box(measured)
        payload(replies[5])
        assert target.is_file() and target.stat().st_size > 0
        digest = hashlib.sha256(target.read_bytes()).hexdigest()
        reopened, reopen = observe(
            cli, root, initialize() + [execute(2, "inspect.measure", {})], target
        )
        assert reopened[1]["protocolVersion"] == "2025-06-18"
        reopen["geometry"] = verify_box(payload(reopened[2]))
        assert hashlib.sha256(target.read_bytes()).hexdigest() == digest
        report = {
            "result": "passed",
            "scope": "trusted fixed headless observation only",
            "solidcraft": CONFIG["solidcraft"],
            "stage": stage,
            "reopen": reopen,
            "saved_bytes": target.stat().st_size,
            "saved_sha256": digest,
            "saved_file_unchanged": True,
        }
        output = Path("build/staging-host-evidence.json")
        output.write_text(json.dumps(report, indent=2), encoding="utf-8")
        print(json.dumps(report, indent=2), flush=True)


if __name__ == "__main__":
    main()
