"""Fixed real desktop experiment for document-scoped transactions (#309)."""

import json
import queue
import subprocess
import threading
import time
from collections.abc import Callable
from pathlib import Path

from .staging_host_probe import MAX_OUTPUT, initialize, payload, request, unique


def qualify(
    cli: Path, port: int, root: Path, env: dict, cad: Callable[..., dict]
) -> dict:
    """Observe direct document isolation and cleanup on an isolated test desktop."""
    original = cad("document.revision")
    original_measure = cad(
        "engine.execute", {"command": "inspect.measure", "params": {}}
    )
    before = cad("engine.execute", {"command": "document.list", "params": {}})
    evidence = {"result": "incomplete", "calls": [], "production_ready": False}
    started = time.monotonic()
    proc = subprocess.Popen(
        [
            str(cli),
            "mcp",
            "--connect",
            f"127.0.0.1:{port}",
            "--structured",
            "--all-tools",
            "--allow-path",
            str(root),
        ],
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    )
    replies = queue.Queue()

    def reader():
        try:
            while line := proc.stdout.readline(MAX_OUTPUT + 1):
                if len(line) > MAX_OUTPUT:
                    raise ValueError("Desktop probe response quota")
                replies.put(json.loads(line, object_pairs_hook=unique))
        except Exception as error:
            replies.put(error)
        finally:
            replies.put(EOFError("Desktop probe ended"))

    threading.Thread(target=reader, daemon=True).start()

    def exchange(message):
        raw = json.dumps(message).encode() + b"\n"
        proc.stdin.write(raw)
        proc.stdin.flush()
        if "id" not in message:
            return None
        start = time.monotonic()
        while True:
            result = replies.get(timeout=max(0.01, 30 - (time.monotonic() - start)))
            if isinstance(result, Exception):
                raise result
            assert result["jsonrpc"] == "2.0"
            if "id" not in result:
                assert isinstance(result.get("method"), str)
                assert time.monotonic() - start < 30
                continue
            assert result["id"] == message["id"], result
            assert "error" not in result, result
            reply = result["result"]
            evidence["calls"].append(
                {
                    "method": message["method"],
                    "command": message.get("params", {})
                    .get("arguments", {})
                    .get("command"),
                    "tool_error": reply.get("isError", False),
                    "elapsed_ms": round((time.monotonic() - start) * 1000),
                }
            )
            return reply

    next_id = 3

    def execute(command, params, document=None, denied=False):
        nonlocal next_id
        arguments = {"command": command, "params": params}
        if document is not None:
            arguments["document"] = document
        reply = exchange(
            request(next_id, "tools/call", {"name": "execute", "arguments": arguments})
        )
        next_id += 1
        if denied:
            assert reply.get("isError") is True, reply
            return reply
        return payload(reply)

    def verify_original():
        assert cad("document.revision") == original
        assert (
            cad("engine.execute", {"command": "inspect.measure", "params": {}})
            == original_measure
        )

    def inventory():
        return cad("engine.execute", {"command": "document.list", "params": {}})

    try:
        init, notify = initialize()
        assert exchange(init)["protocolVersion"] == "2025-06-18"
        exchange(notify)
        tools = exchange(request(2, "tools/list", {}))["tools"]
        assert "execute" in {tool["name"] for tool in tools}
        target = execute(
            "file.new", {"name": "Remote transaction probe", "new_tab": True}
        )["document_id"]
        assert target not in {doc["document_id"] for doc in before["documents"]}
        execute("document.activate", {"document_id": original["document_id"]})
        verify_original()
        blank = execute("inspect.measure", {}, target)
        assert blank["body_count"] == 0
        checkpoint = execute("edit.checkpoint", {}, target)["checkpoint"]
        execute("solid.box", {"length": 20, "width": 10, "height": 5}, target)
        measured = execute("inspect.measure", {}, target)
        independent = cad(
            "engine.execute",
            {"command": "inspect.measure", "params": {}, "document": target},
        )
        assert measured == independent
        assert measured["body_count"] == 1
        assert measured["bodies"][0]["closed"] is True
        assert abs(measured["bodies"][0]["volume_mm3"] - 1000) < 0.001
        evidence["background_geometry"] = measured
        verify_original()
        execute(
            "solid.box",
            {"length": 1, "width": 1, "height": 1},
            "nonexistent-probe-document",
            denied=True,
        )
        execute(
            "document.close",
            {"document_id": original["document_id"]},
            target,
            denied=True,
        )
        execute("document.close", {"document_id": target}, target, denied=True)
        assert execute("inspect.measure", {}, target) == measured
        verify_original()
        evidence["unknown_target_and_dirty_close_refused"] = True
        restored = execute(
            "edit.restore_checkpoint", {"checkpoint": checkpoint}, target
        )
        assert restored["restored"] is True
        restored_measure = execute("inspect.measure", {}, target)
        assert restored_measure["body_count"] == 0
        assert (
            cad(
                "engine.execute",
                {"command": "inspect.measure", "params": {}, "document": target},
            )["body_count"]
            == 0
        )
        evidence["rollback_geometry_restored"] = True
        row = next(
            doc for doc in inventory()["documents"] if doc["document_id"] == target
        )
        assert row["path"] is None
        evidence["dirty_after_restore"] = row["dirty"]
        if row["dirty"]:
            execute("document.close", {"document_id": target}, target, denied=True)
            after = inventory()
            assert target in {doc["document_id"] for doc in after["documents"]}
            evidence["cleanup"] = "dirty close refused; disposable tab retained"
            assert {doc["document_id"] for doc in after["documents"]} == {
                doc["document_id"] for doc in before["documents"]
            } | {target}
        else:
            closed = execute("document.close", {"document_id": target}, target)
            assert closed["closed_document_id"] == target
            assert inventory() == before
            evidence["cleanup"] = "clean targeted close succeeded"
        verify_original()
        evidence["original_preserved"] = True
        evidence["headless_save_open_used"] = False
        evidence["result"] = "observed"
        evidence["baseline_observation_ms"] = round(
            (time.monotonic() - started) * 1000
        )
        # A separate disposable target characterizes interleaving by another
        # authorized desktop actor. Never apply this rollback to a user's work.
        concurrent = execute(
            "file.new", {"name": "Disposable interleaving probe", "new_tab": True}
        )["document_id"]
        assert concurrent != target
        execute("document.activate", {"document_id": original["document_id"]})
        verify_original()
        checkpoint2 = execute("edit.checkpoint", {}, concurrent)["checkpoint"]
        execute(
            "solid.box",
            {
                "length": 2,
                "width": 3,
                "height": 4,
                "corner": [0, 0, 0],
                "body_name": "ProbeOwned",
                "operation": "new",
            },
            concurrent,
        )
        owned_revision = cad("document.revision", {"document": concurrent})
        assert owned_revision["document_id"] == concurrent
        # Independent control connection, representing a user/other client.
        cad(
            "engine.execute",
            {
                "document": concurrent,
                "command": "solid.box",
                "params": {
                    "length": 3,
                    "width": 4,
                    "height": 5,
                    "corner": [20, 0, 0],
                    "body_name": "ProbeForeign",
                    "operation": "new",
                },
            },
        )
        foreign_revision = cad("document.revision", {"document": concurrent})
        assert foreign_revision["document_id"] == concurrent
        assert foreign_revision["revision"] != owned_revision["revision"]
        foreign_geometry = execute("inspect.measure", {}, concurrent)
        assert foreign_geometry["body_count"] == 2
        assert all(b["closed"] is True for b in foreign_geometry["bodies"])
        assert all(
            abs(actual - expected) < 0.001
            for actual, expected in zip(
                sorted(b["volume_mm3"] for b in foreign_geometry["bodies"]),
                (24.0, 60.0),
                strict=True,
            )
        )
        verify_original()
        # This is deliberately an unsupported/negative guard probe. The public
        # Execute schema does not advertise expected_revision. A success is
        # evidence that this proposed spelling must NOT be used as a guard.
        try:
            cad(
                "engine.execute",
                {
                    "document": concurrent,
                    "expected_revision": owned_revision["revision"],
                    "command": "solid.box",
                    "params": {
                        "length": 1,
                        "width": 2,
                        "height": 3,
                        "corner": [40, 0, 0],
                        "body_name": "ProbeStale",
                        "operation": "new",
                    },
                },
            )
            stale_guard_refused = False
        except AssertionError as error:
            assert len(error.args) == 1 and isinstance(error.args[0], dict)
            assert error.args[0].get("ok") is False
            assert isinstance(error.args[0].get("error"), str)
            stale_guard_refused = True
        after_guard = execute("inspect.measure", {}, concurrent)
        if stale_guard_refused:
            assert after_guard == foreign_geometry
        else:
            assert after_guard["body_count"] == 3
            assert all(b["closed"] is True for b in after_guard["bodies"])
            assert all(
                abs(actual - expected) < 0.001
                for actual, expected in zip(
                    sorted(b["volume_mm3"] for b in after_guard["bodies"]),
                    (6.0, 24.0, 60.0),
                    strict=True,
                )
            )
        verify_original()
        evidence["interleaving"] = {
            "owned_revision": owned_revision["revision"],
            "foreign_revision": foreign_revision["revision"],
            "foreign_edit_observed": True,
            "unsupported_expected_revision_refused": stale_guard_refused,
            "geometry_before_raw_rollback": after_guard,
        }
        # Characterize raw checkpoint semantics in the disposable target only.
        # A refusal is acceptable observation; never force-close a dirty target.
        raw = exchange(
            request(
                next_id,
                "tools/call",
                {
                    "name": "execute",
                    "arguments": {
                        "command": "edit.restore_checkpoint",
                        "params": {"checkpoint": checkpoint2},
                        "document": concurrent,
                    },
                },
            )
        )
        next_id += 1
        after_rollback = execute("inspect.measure", {}, concurrent)
        if raw.get("isError") is True:
            assert after_rollback == after_guard
            evidence["interleaving"]["raw_rollback"] = "refused"
        else:
            assert payload(raw)["restored"] is True
            assert after_rollback["body_count"] == 0
            evidence["interleaving"]["raw_rollback"] = (
                "restored checkpoint and removed independent actor geometry"
            )
        row = next(
            doc
            for doc in inventory()["documents"]
            if doc["document_id"] == concurrent
        )
        if row["dirty"]:
            execute(
                "document.close", {"document_id": concurrent}, concurrent, denied=True
            )
            evidence["interleaving"]["cleanup"] = "dirty target retained"
        else:
            closed = execute("document.close", {"document_id": concurrent}, concurrent)
            assert closed["closed_document_id"] == concurrent
            evidence["interleaving"]["cleanup"] = "clean targeted close succeeded"
        verify_original()
        evidence["remaining_gate"] = "atomic ownership and concurrent edit protection"
        return evidence
    except Exception as error:
        evidence["error_type"] = type(error).__name__
        evidence["error"] = str(error)[:2000]
        raise
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=5)
        evidence["elapsed_ms"] = round((time.monotonic() - started) * 1000)
        Path("build/desktop-transaction-probe.json").write_text(
            json.dumps(evidence, indent=2), encoding="utf-8"
        )
