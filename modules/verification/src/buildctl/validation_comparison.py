"""Same-runner comparison of the two existing validation packaging adapters."""

import json
import shutil
import statistics
import sys
import tempfile
from collections.abc import Callable
from pathlib import Path

from . import validation_package as package

# Counterbalance the order of six fresh-process measurements. Compilation and
# upstream worker acceptance happen before measurement, not between trials.
ORDER = ("paired", "linked", "linked", "paired", "paired", "linked")


def compare(
    root: Path,
    runtime: Path,
    identity: dict,
    command: Callable[..., None],
    build_adapter: Callable[..., Path],
) -> dict:
    """Measure paired and linked validation adapters against the same freshly built guest."""
    if sys.platform != "linux" or not Path("/proc/self/status").is_file():
        raise ValueError("Same-runner resource comparison requires Linux procfs")
    protected = (
        root / "Cargo.lock",
        root / "tests/wasm-cad/Cargo.lock",
        runtime / "Cargo.lock",
    )
    locks = [package.digest(path) for path in protected]
    try:
        # Worker preparation produces the exact guest it actually embeds.
        # Do not call build_guest again; that would be a different build.
        manifest_path = runtime / "build/validation-guest.json"
        manifest_path.unlink(missing_ok=True)
        expected = package.build(root, runtime, identity, command)
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        guest, observed = package.verify_guest(
            runtime / "build", manifest, identity, locks[-1:]
        )
        if expected != observed:
            raise ValueError("Paired worker and fresh guest identities differ")
        package.verify_linked_lock(root, runtime, identity["runtime"]["revision"])
        (root / "build/validation-guest.json").write_text(
            json.dumps(manifest, indent=2), encoding="utf-8"
        )
        with tempfile.TemporaryDirectory(prefix="validation-comparison-") as directory:
            folder = Path(directory)
            paired, linked = folder / "paired", folder / "linked"
            paired.mkdir()
            linked.mkdir()
            shutil.copy2(root / "target/debug" / package.NAME, paired / package.NAME)
            binaries = {
                "paired": build_adapter("paired", expected, None, paired),
                "linked": build_adapter("linked", expected, guest.resolve(), linked),
            }
            if package.digest(guest) != expected["guest_sha256"]:
                raise ValueError(
                    "Shared guest changed while compiling consumer binaries"
                )
            if any(
                package.embedded_identity(binary) != expected
                for binary in binaries.values()
            ):
                raise ValueError(
                    "Application identities differ from the actual shared guest"
                )
            if (linked / package.NAME).exists():
                raise ValueError("Linked binary unexpectedly has a sibling worker")
            rows = []
            for adapter in ORDER:
                binary = binaries[adapter]
                if adapter == "paired":
                    proof = package.qualify(root, binary, identity, cwd=paired)
                else:
                    proof = package.qualify_linked(root, binary, identity)
                rows.append({"adapter": adapter, **proof})
            report = summarize(rows, expected, locks)
            path = root / "build/validation-comparison.json"
            path.write_text(json.dumps(report, indent=2), encoding="utf-8")
            print(
                "VALIDATION_COMPARISON " + json.dumps(report, sort_keys=True),
                flush=True,
            )
            return report
    finally:
        if [package.digest(path) for path in protected] != locks:
            raise ValueError("Comparison changed committed locks")


def summarize(rows: list[dict], expected: dict, locks: list[str]) -> dict:
    """Verify comparable trials and summarize observed resources and elapsed times."""
    if tuple(row["adapter"] for row in rows) != ORDER:
        raise ValueError("Incomplete or reordered comparison")
    if any(
        row["identity"] != expected
        or row["result"] != "passed"
        or set(row["cases"]) != package.CASES
        for row in rows
    ):
        raise ValueError(
            "Comparison did not use the exact same qualified guest and cases"
        )
    metrics = {}
    for adapter in ("paired", "linked"):
        trials = [row for row in rows if row["adapter"] == adapter]
        if len({row["binary_sha256"] for row in trials}) != 1:
            raise ValueError("Consumer binary changed during comparison")
        if adapter == "paired" and len({row["worker_sha256"] for row in trials}) != 1:
            raise ValueError("Worker binary changed during comparison")
        if adapter == "linked" and not all(
            row.get("no_sibling") is True for row in trials
        ):
            raise ValueError("Linked trial lacks isolated acceptance")
        observations = [row["resource_observation"] for row in trials]
        if any(
            value.get("status") not in ("sampled", "partial")
            or not value.get("complete_samples")
            for value in observations
        ):
            raise ValueError("Missing real resource observation")
        rss = [value["aggregate_peak_rss_bytes"] for value in observations]
        elapsed = [row["self_test_seconds"] for row in trials]
        metrics[adapter] = {
            "total_binary_bytes": trials[0]["binary_bytes"]
            + trials[0].get("worker_bytes", 0),
            "rss_bytes": rss,
            "median_rss_bytes": statistics.median(rss),
            "elapsed_seconds": elapsed,
            "median_seconds": statistics.median(elapsed),
            "partial_samples": [value["partial_samples"] for value in observations],
            "max_descendants_observed": [
                value["max_descendants_observed"] for value in observations
            ],
        }
    return {
        "schema": 1,
        "result": "passed",
        "identity": expected,
        "lock_sha256": locks,
        "order": list(ORDER),
        "metrics": metrics,
        "trials": rows,
        "limitations": "Fresh process self-test only; sampled RSS can miss peaks and count shared pages twice. "
        "Not desktop responsiveness, exact peak usage, or native crash containment. "
        "No default-selection decision.",
    }
