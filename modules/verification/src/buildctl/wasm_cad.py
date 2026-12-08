"""Explicit experimental lock maintenance and actual shared WASM/CAD qualification."""

import base64
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import time
import tomllib
from pathlib import Path

from remote_qualification import flange_geometry, native_cases

from . import unified_guest

ROOT = Path(__file__).resolve().parents[4]
RUNTIME = ROOT / ".deps/forge-runtime"
HOST = RUNTIME / "crates/forge-runtime-host"
HOST_PACKAGE = "forge-wasmtime-probe"
RUNTIME_URL = "https://github.com/brainboxemb/lib.rs.cad.forge.runtime.git"
QUALIFICATION = ROOT / "tests/wasm-cad"
CONTRACTS = ROOT / "src/wasm_contract"
OUTPUT = ROOT / "build"
LOCK = QUALIFICATION / "Cargo.lock"
PROTECTED = (ROOT / "Cargo.lock", RUNTIME / "Cargo.lock")
# Whole-suite wall clock budget, not a guest or individual CAD operation limit.
PRIVATE_CAD_TIMEOUT_SECONDS = 420

HISTORICAL_CASES = [
    "actual-box",
    "caught-denial",
    "caught-excess",
    "syntax-error",
    "stale-binding",
    "fresh-recovery",
    "source-a",
    "source-b",
    "source-syntax-error",
    "source-caught-denial",
    "source-stale",
    "source-fresh-recovery",
    "source-symbolic-unsupported",
]
PROJECT_CASES = [
    "project-source",
    "project-helper-overlay",
    "project-missing-import",
]
PUBLICATION_CASES = [
    "source-stale",
    "permission-revoked",
    "wrong-owner",
    "owner-lost",
    "desktop-stale",
    "publish",
    "job-publish",
    "job-denied",
    "job-owner-lost",
]
PUBLICATION_OUTCOMES = [False, False, False, False, False, True, True, False, False]
EDITOR_CASES = [
    "local-box",
    "remote-denied",
    "unsupported-no-publication",
    "local-recovery",
    "local-catalog-box",
    "local-catalog-height-variant",
    "local-project",
    "local-project-unsaved-helper",
    "local-project-missing-import",
]
AGENT_EDITOR_CASES = [
    "local-agent-created",
    "local-agent-updated",
    "local-agent-denied",
]


def verify_agent_editor(report: dict, integrated: bool) -> None:
    """Require actual local author-to-run evidence, not just a case name."""
    rows = report.get("agent_runs", [])
    if not integrated:
        if rows:
            raise ValueError("Unexpected Assistant evidence in non-integrated editor")
        return
    if len(rows) != 3:
        raise ValueError("Incomplete Assistant local Run evidence")
    for row, name, volume in zip(
        rows, ("created", "updated", "denied"), (6, 120, None), strict=True
    ):
        if (
            row.get("case") != name
            or row.get("volume_mm3") != volume
            or row.get("assistant_origin") is not True
            or row.get("remote_run_denied") is not True
            or row.get("source_preserved") is not True
            or row.get("published") is not (volume is not None)
            or not str(row.get("model_id", "")).startswith("model-")
            or type(row.get("model_revision")) is not int
            or row["model_revision"] < (2 if name == "updated" else 1)
        ):
            raise ValueError("Invalid Assistant local Run evidence")


def digest(path: Path) -> str:
    """Return the SHA-256 digest of the supplied file."""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def dependencies(path: Path) -> set[tuple[str, str, str | None, str | None]]:
    """Read external dependency identities from a committed Cargo lock."""
    return {
        (p["name"], p["version"], p.get("source"), p.get("checksum"))
        for p in tomllib.loads(path.read_text(encoding="utf-8"))["package"]
        if "source" in p
    }


def command(
    *args: str | Path, env: dict[str, str] | None = None, timeout: int = 1500
) -> None:
    """Run a bounded qualification command from the repository root."""
    subprocess.run(
        [str(a) for a in args], cwd=ROOT, env=env, check=True, timeout=timeout
    )


def lock(*, refresh: bool = False) -> None:
    """Explicitly prepare or refresh the separately locked qualification workspace."""
    if LOCK.exists() and not refresh:
        raise ValueError("Experimental lock already exists; no implicit refresh")
    if refresh and not LOCK.is_file():
        raise ValueError("Explicit refresh requires an existing experimental lock")
    previous = LOCK.read_bytes() if refresh else None
    try:
        # Bootstrap from the qualified upstream lock. On refresh retain the
        # existing committed graph so unrelated registry releases cannot drift
        # into the resolution. Cargo and verify_lock still qualify the result.
        if not refresh:
            shutil.copyfile(RUNTIME / "Cargo.lock", LOCK)
        for flags in ([], ["--locked"]):
            subprocess.run(
                [
                    "cargo",
                    "metadata",
                    "--manifest-path",
                    str(QUALIFICATION / "Cargo.toml"),
                    "--format-version",
                    "1",
                    *flags,
                ],
                cwd=ROOT,
                check=True,
                timeout=600,
                stdout=subprocess.DEVNULL,
            )
        verify_lock()
        shutil.copyfile(LOCK, OUTPUT / "wasm-cad-Cargo.lock")
        encoded = base64.b64encode(LOCK.read_bytes()).decode("ascii")
        print("WASM_CAD_LOCK_BASE64_BEGIN")
        for start in range(0, len(encoded), 120):
            print(encoded[start : start + 120])
        print("WASM_CAD_LOCK_BASE64_END", flush=True)
    except BaseException:
        if previous is None:
            LOCK.unlink(missing_ok=True)
        else:
            LOCK.write_bytes(previous)
        raise


def verify_lock() -> dict:
    """Verify the reachable host dependency graph against the exact Runtime lock."""
    # The consolidated lock also contains native/guest-only dependencies.
    # Compare the actual reachable host graph, not the whole upstream workspace.
    revision = subprocess.check_output(
        ["git", "-C", str(RUNTIME), "rev-parse", "HEAD"], text=True, timeout=30
    ).strip()
    spec = tomllib.loads((QUALIFICATION / "Cargo.toml").read_text(encoding="utf-8"))[
        "dependencies"
    ][HOST_PACKAGE]
    if spec.get("git") != RUNTIME_URL or spec.get("rev") != revision or "path" in spec:
        raise ValueError("Host Git dependency differs from the exact Runtime checkout")
    source = f"git+{RUNTIME_URL}?rev={revision}#{revision}"
    target = next(
        line.split(": ", 1)[1]
        for line in subprocess.check_output(
            ["rustc", "-vV"], text=True, timeout=30
        ).splitlines()
        if line.startswith("host: ")
    )

    def metadata(manifest, *flags):
        return json.loads(
            subprocess.check_output(
                [
                    "cargo",
                    "metadata",
                    "--locked",
                    "--format-version",
                    "1",
                    "--manifest-path",
                    str(manifest),
                    "--filter-platform",
                    target,
                    "--no-default-features",
                    *flags,
                ],
                cwd=ROOT,
                timeout=600,
            )
        )

    upstream = host_identities(
        metadata(HOST / "Cargo.toml", "--features", "execution,project-preprocessor"),
        RUNTIME / "Cargo.lock",
        None,
    )
    actual = host_identities(metadata(QUALIFICATION / "Cargo.toml"), LOCK, source)
    graph = compare_host_graphs(upstream, actual)
    accepted = dependencies(ROOT / "Cargo.lock") | dependencies(RUNTIME / "Cargo.lock")
    extra = {row for row in dependencies(LOCK) if row[2] != source} - accepted
    if extra:
        raise ValueError(f"Unaccepted qualification lock identities: {sorted(extra)}")
    print(f"Locked host graph: {graph}", flush=True)
    return graph


def compare_host_graphs(upstream: set[tuple], actual: set[tuple]) -> dict:
    """Admit only qualified identities; workspace feature union can add unused edges."""
    if not actual or not actual <= upstream:
        raise ValueError(
            f"Unaccepted host graph identities: {sorted(actual - upstream)}"
        )
    return {
        "actual_packages": len(actual),
        "workspace_packages": len(upstream),
        "workspace_only": [list(row) for row in sorted(upstream - actual)],
    }


def host_identities(metadata: dict, lock: Path, source: str | None) -> set[tuple]:
    """Return exact reachable external host identities, excluding the host itself."""
    rows = tomllib.loads(lock.read_text(encoding="utf-8"))["package"]
    locked = {(p["name"], p["version"], p.get("source")): p for p in rows}
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {p["id"]: p for p in metadata["resolve"]["nodes"]}
    hosts = [p for p in packages.values() if p["name"] == HOST_PACKAGE]
    if len(hosts) != 1 or hosts[0].get("source") != source:
        raise ValueError("Expected exactly one pinned host package")
    host = hosts[0]
    pending, seen, identities = [host["id"]], set(), set()
    while pending:
        package_id = pending.pop()
        if package_id in seen:
            continue
        seen.add(package_id)
        p = packages[package_id]
        key = (p["name"], p["version"], p.get("source"))
        if key not in locked:
            raise ValueError(f"Host graph package not present in lock: {key}")
        if package_id != host["id"]:
            if not key[2]:
                raise ValueError(f"Unexpected local dependency of host: {key}")
            identities.add((*key, locked[key].get("checksum")))
        pending.extend(dep["pkg"] for dep in nodes[package_id]["deps"])
    return identities


def verify_named_reference() -> dict:
    """Verify consumer-owned grants and exact independent SolidCraft reference records."""
    folder = CONTRACTS
    source_path = folder / "describe-source.json"
    if (
        _git_blob(source_path.read_bytes())
        != "3a85cb137fbfac32f99cc0eeb283254160b2c15f"
    ):
        raise ValueError("Reviewed schema capture provenance differs")
    source = json.loads(source_path.read_bytes())
    manifest_path = folder / "manifest.json"
    raw = manifest_path.read_bytes()
    if _git_blob(raw) != "9078a9e48217956fcf9217fdfb53348c1353c826":
        raise ValueError("Consumer literal manifest differs from reviewed policy")
    manifest = json.loads(raw)
    if (
        source["backend"] != "solidcraft"
        or source["version"] != manifest["backend_version"]
        or source["registry_sha256"] != manifest["registry_sha256"]
        or manifest["reference_revision"] != "ccc943d1c0678ccd9431bc8f00ee84a6b420b40e"
    ):
        raise ValueError("Reviewed schema capture provenance differs")
    expected = {"manifest.json", "describe-source.json"}
    for name, row in manifest["commands"].items():
        filename = name + ".json"
        expected.add(filename)
        raw = (folder / filename).read_bytes()
        if len(raw) != row["bytes"] or _git_blob(raw) != row["blob"]:
            raise ValueError(f"Named schema record differs from reviewed blob: {name}")
    if {p.name for p in folder.iterdir()} != expected:
        raise ValueError("Unexpected named reference inventory")
    return {
        "reference_revision": manifest["reference_revision"],
        "reviewed_registry_sha256": manifest["registry_sha256"],
        "manifest_sha256": digest(manifest_path),
        "records": {name: row["blob"] for name, row in manifest["commands"].items()},
    }


def verify_named_results(actual: dict) -> list[str]:
    """Verify the independent expected named CAD qualification results."""
    expected = [
        "named-box",
        "named-sphere",
        "named-mixed",
        "named-denied",
        "named-duplicate",
        "named-partial-denial",
        "named-foreign-body",
        "named-malformed-reply",
        "named-foreign-measure",
        "named-peer-error",
        "named-fresh-recovery",
    ]
    rows = actual["named_cases"]
    if [r["name"] for r in rows] != expected:
        raise ValueError("Incomplete real named CAD gate")
    outcomes = [
        ("completed", 2, 2, 2),
        ("completed", 2, 2, 2),
        ("completed", 3, 3, 3),
        ("denied", 1, 0, 0),
        ("invalid_transport", 0, 0, 0),
        ("denied", 2, 1, 1),
        ("handler_failed", 1, 0, 1),
        ("handler_failed", 1, 0, 1),
        ("handler_failed", 2, 1, 2),
        ("handler_failed", 1, 0, 0),
        ("completed", 2, 2, 2),
    ]
    for row, (status, dispatched, delivered, native_calls) in zip(
        rows, outcomes, strict=True
    ):
        native = row["native"]
        if (
            row["metrics"]["status"] != status
            or row["metrics"]["dispatched"] != dispatched
            or row["metrics"]["delivered"] != delivered
            or row["native_calls"] != native_calls
            or row["finished"] != (status == "completed")
        ):
            raise ValueError("Named public Runtime outcome differs")
        if (
            row["published"] is not False
            or native["published"] is not False
            or native["backend"]["live_selected_schemas_matched"] is not True
            or native["stage"]["cleanup_verified"] is not True
        ):
            raise ValueError("Named stage evidence incomplete")
        if row["finished"]:
            if (
                row["failure"] is not None
                or native["saved_file_unchanged"] is not True
                or native["reopen"]["cleanup_verified"] is not True
                or native["saved_bytes"] <= 0
            ):
                raise ValueError("Named reopen evidence incomplete")
        elif native["saved"] is not False:
            raise ValueError("Denied named run saved a model")
    return expected


def execution_identity(root: Path = ROOT) -> tuple[Path, dict, dict]:
    """Read and verify the exact prepared execution guest before embedding it."""
    runtime = root / ".deps/forge-runtime"
    build_identity = json.loads((root / "build/build-identity.json").read_text())
    guest, identity, _ = unified_guest.identity(runtime, build_identity)
    return guest, identity, build_identity


def verify_unified_historical_results(actual: dict) -> None:
    """Fail closed on any missing ABI4 outcome or private-stage evidence."""
    outcomes = [
        ("completed", 2, 2),
        ("denied", 1, 0),
        ("limit_exceeded", 2, 2),
        ("guest_failed", 0, 0),
        ("completed", 2, 2),
        ("completed", 2, 2),
        ("completed", 2, 2),
        ("completed", 2, 2),
        ("guest_failed", 0, 0),
        ("denied", 1, 0),
        ("completed", 2, 2),
        ("completed", 2, 2),
        ("denied", 1, 0),
    ]
    rows = actual["cases"]
    if actual.get("historical_cases_abi") != 4 or len(rows) != len(outcomes):
        raise ValueError("Missing unified historical regression inventory")
    for index, (row, (status, dispatched, delivered)) in enumerate(
        zip(rows, outcomes, strict=True)
    ):
        metrics, native = row["metrics"], row["native"]
        if (
            (metrics["status"], metrics["dispatched"], metrics["delivered"])
            != (status, dispatched, delivered)
            or metrics["sink_failed"]
            or metrics["events_dropped"]
            or native["published"] is not False
            or native["stage"]["cleanup_verified"] is not True
            or (index == 2 and metrics["attempted"] != 3)
            or (status != "completed" and native["saved"] is not False)
            or (
                status == "completed"
                and (
                    native["saved_file_unchanged"] is not True
                    or native["reopen"]["cleanup_verified"] is not True
                )
            )
            or (row["owner_rejection"] is not None) != (index in (4, 10))
        ):
            raise ValueError(f"Incomplete unified historical evidence: {row['name']}")


def verify_native_parity_results(actual: dict) -> list[str]:
    """Check exact shared fixture identity, independently reopened CAD and diagnostics."""
    fixtures = native_cases.parity_fixtures(flange_geometry.load_contract())
    rows = actual.get("native_parity_cases", [])
    if [row.get("fixture") for row in rows] != fixtures:
        raise ValueError("Incomplete or changed native parity fixture inventory")
    for row, fixture in zip(rows, fixtures, strict=True):
        native, metrics, guest = row["native"], row["metrics"], row["guest"]
        if (
            row.get("published") is not False
            or native.get("published") is not False
            or native["stage"].get("cleanup_verified") is not True
            or metrics.get("sink_failed") is not False
            or metrics.get("events_dropped") != 0
            or row.get("trace_dropped") != 0
        ):
            raise ValueError("Native parity publication or cleanup mismatch")
        if "expected_volumes_mm3" in fixture:
            volumes = fixture["expected_volumes_mm3"]
            geometry = native["geometry"]
            if (
                metrics.get("status") != "completed"
                or metrics.get("delivered") != 2
                or native.get("saved_file_unchanged") is not True
                or native["reopen"].get("cleanup_verified") is not True
                or guest.get("ok") is not True
                or guest.get("native_calls") != 1
                or guest.get("bodies") != [b["name"] for b in geometry["bodies"]]
                or "hello from model" not in guest["log"]["text"]
            ):
                raise ValueError("Native parity positive result mismatch")
            try:
                native_cases.check_volumes(guest["volumes_mm3"], volumes)
                native_cases.check_measure(geometry, volumes)
            except AssertionError as error:
                raise ValueError(
                    "Native parity independent geometry mismatch"
                ) from error
        elif (
            metrics.get("status") != "guest_failed"
            or metrics.get("dispatched") != 0
            or metrics.get("delivered") != 0
            or native.get("saved") is not False
            or guest.get("diagnostic", {}).get("code") != fixture["expected_code"]
        ):
            raise ValueError("Native parity negative diagnostic mismatch")
    return [fixture["name"] for fixture in fixtures]


def test(cli: Path, editor: Path | None = None, *, private_only: bool = False) -> None:
    """Qualify real isolated WASM CAD, then desktop paths unless private-only."""
    if private_only and editor is not None:
        raise ValueError(
            "Private qualification cannot replace an integrated editor gate"
        )
    if not cli.is_absolute() or not cli.is_file():
        raise ValueError("Expected qualified native CLI")
    host_graph = verify_lock()
    named_reference = verify_named_reference()
    editor_contract = ROOT / "src/wasm_editor_contract"
    catalog_contract = ROOT / "tests/fixtures/catalog/simple-box"
    for filename in ("manifest.json", "parameters.add.json"):
        if (editor_contract / filename).read_bytes() != (
            catalog_contract / filename
        ).read_bytes():
            raise ValueError(f"Editor grant differs from qualified catalog: {filename}")
    if {p.name for p in editor_contract.iterdir()} != {
        "manifest.json",
        "parameters.add.json",
    }:
        raise ValueError("Unexpected editor grant inventory")
    editor_manifest = (editor_contract / "manifest.json").read_bytes()
    if (
        hashlib.sha1(
            f"blob {len(editor_manifest)}".encode("ascii") + bytes(1) + editor_manifest
        ).hexdigest()
        != "60b096076a188d32ec81261cacf40929fa3ef21b"
    ):
        raise ValueError("Editor manifest differs from reviewed policy")
    before = digest(LOCK)
    # Every private and desktop profile uses the exact same product guest.
    dynamic, identity, build_identity = execution_identity()
    target = ROOT / ".cache/wasm-cad-target"
    command(
        "cargo",
        "build",
        "--locked",
        "--manifest-path",
        QUALIFICATION / "Cargo.toml",
        env=dict(os.environ, CARGO_TARGET_DIR=str(target)),
    )
    suffix = ".exe" if os.name == "nt" else ""
    binary = target / "debug" / f"forge-wasm-cad-qualification{suffix}"
    report = OUTPUT / "wasm-cad-results.json"
    report.unlink(missing_ok=True)
    parity_input = OUTPUT / "native-parity-input.json"
    parity_input.write_text(
        json.dumps(
            native_cases.parity_fixtures(flange_geometry.load_contract()), indent=2
        ),
        encoding="utf-8",
    )
    started = time.monotonic()
    print(
        f"Private WASM CAD suite starting (budget {PRIVATE_CAD_TIMEOUT_SECONDS}s)",
        flush=True,
    )
    try:
        command(
            binary,
            "--unified-private",
            dynamic,
            cli,
            report,
            parity_input,
            timeout=PRIVATE_CAD_TIMEOUT_SECONDS,
        )
    finally:
        print(
            f"Private WASM CAD suite elapsed: {time.monotonic() - started:.1f}s",
            flush=True,
        )
    actual = json.loads(report.read_text())
    parity_cases = verify_native_parity_results(actual)
    rows = actual["cases"]
    verify_unified_historical_results(actual)
    expected = HISTORICAL_CASES
    if actual["result"] != "passed" or [r["name"] for r in rows] != expected:
        raise ValueError("Incomplete real CAD gate")
    if any(r["published"] is not False for r in rows):
        raise ValueError("Experimental gate must not publish")
    if [r["authorized"] for r in rows] != [
        True,
        False,
        False,
        False,
        False,
        True,
        True,
        True,
        False,
        False,
        False,
        True,
        False,
    ]:
        raise ValueError("Unexpected authorization")
    named_cases = verify_named_results(actual)
    consumer_cases = [
        "unknown-before-create",
        "unknown-after-create",
        "duplicate-body",
        "fresh-recovery",
    ]
    consumer_rows = actual["consumer_admission_cases"]
    if (
        [r["name"] for r in consumer_rows] != consumer_cases
        or any(r["published"] is not False for r in consumer_rows)
        or any(r["native"]["saved"] is not False for r in consumer_rows[:-1])
        or consumer_rows[-1]["native"]["geometry"]["body_count"] != 1
    ):
        raise ValueError("Incomplete independent consumer admission evidence")
    generic_cases = [
        "generic-box",
        "generic-sphere",
        "generic-mixed",
        "generic-caught-denial",
        "generic-malformed-json",
        "generic-partial-denial",
        "generic-fresh-recovery",
    ]
    generic_rows = actual["generic_cases"]
    if (
        [r["name"] for r in generic_rows] != generic_cases
        or [r["metrics"]["status"] for r in generic_rows]
        != [
            "completed",
            "completed",
            "completed",
            "denied",
            "invalid_transport",
            "denied",
            "completed",
        ]
        or any(
            r["published"] is not False
            or r["native"]["published"] is not False
            or r["native"]["stage"]["cleanup_verified"] is not True
            or r["metrics"]["sink_failed"]
            or r["metrics"]["events_dropped"]
            for r in generic_rows
        )
        or any(r["native"]["saved"] is not False for r in generic_rows[3:6])
        or any(
            r["native"]["saved_file_unchanged"] is not True
            for r in generic_rows[:3] + generic_rows[6:]
        )
    ):
        raise ValueError("Incomplete real generic Runtime CAD evidence")
    catalog_folder = ROOT / "tests/fixtures/catalog/simple-box"
    for filename, expected_blob in (
        ("model.py", "f618dd0fcea6953d8e88ff39b845093abe497726"),
        ("solidcraft.json", "35893c5e6f178a75a2c476a9f0c62ef845707172"),
        ("parameters.add.json", "4f1ffdfe544366944e7dd2610e8b94e502733484"),
    ):
        raw = (catalog_folder / filename).read_bytes()
        if (
            hashlib.sha1(
                f"blob {len(raw)}".encode("ascii") + bytes(1) + raw
            ).hexdigest()
            != expected_blob
        ):
            raise ValueError(f"Exact catalog fixture identity changed: {filename}")
    catalog_cases = [
        "catalog-simple-box",
        "catalog-height-variant",
        "catalog-duplicate-declaration",
        "catalog-unknown-reference",
        "catalog-unsupported-expression",
        "catalog-fresh-recovery",
    ]
    catalog_rows = actual["catalog_cases"]
    if (
        [r["name"] for r in catalog_rows] != catalog_cases
        or [r["metrics"]["status"] for r in catalog_rows]
        != ["completed", "completed", "denied", "denied", "denied", "completed"]
        or [r["metrics"]["delivered"] for r in catalog_rows] != [5, 5, 1, 0, 1, 5]
        or any(
            r["published"] is not False
            or r["native"]["published"] is not False
            or r["native"]["stage"]["cleanup_verified"] is not True
            or r["metrics"]["sink_failed"]
            or r["metrics"]["events_dropped"]
            for r in catalog_rows
        )
        or any(r["native"]["saved"] is not False for r in catalog_rows[2:5])
        or any(
            r["native"]["saved_file_unchanged"] is not True
            for r in catalog_rows[:2] + catalog_rows[5:]
        )
    ):
        raise ValueError("Incomplete authored catalog Runtime evidence")
    project_rows = actual["project_cases"]
    project_cases = PROJECT_CASES
    if (
        [r["name"] for r in project_rows] != project_cases
        or [r["volume_mm3"] for r in project_rows[:2]] != [600, 900]
        or any(r["published"] is not False for r in project_rows)
        or any(r["metrics"]["status"] != "completed" for r in project_rows[:2])
        or project_rows[-1]["cad_started"] is not False
    ):
        raise ValueError("Incomplete shared project private CAD evidence")
    if private_only:
        if digest(LOCK) != before:
            raise ValueError("Qualification changed experimental lock")
        (OUTPUT / "wasm-cad-verification.json").write_text(
            json.dumps(
                {
                    "result": "passed",
                    "scope": "Actual private WASM CAD only",
                    "platform": platform.system(),
                    "integrated": False,
                    "desktop_publication": "not tested",
                    "build_identity": build_identity,
                    "historical_cases_abi": 4,
                    "private_report_sha256": digest(report),
                    "guest_identity": identity,
                    "host_graph": host_graph,
                    "named_reference": named_reference,
                    "cases": expected,
                    "named_cases": named_cases,
                    "consumer_admission_cases": consumer_cases,
                    "generic_cases": generic_cases,
                    "catalog_cases": catalog_cases,
                    "project_cases": project_cases,
                    "native_parity_cases": parity_cases,
                    "consumer_sha256": digest(binary),
                    "experimental_lock_sha256": before,
                    "cli_sha256": digest(cli),
                },
                indent=2,
            ),
            encoding="utf-8",
        )
        return
    # Integrated previews reuse the exact already built executable, without recompilation.
    integrated = editor is not None
    if not integrated:
        # Build the opt-in editor against the very same qualified guest, not a second guest build.
        env = dict(
            os.environ,
            FORGE_REMOTE_STAGED_GUEST=str(dynamic.resolve()),
            FORGE_REMOTE_STAGED_IDENTITY=json.dumps(identity),
            FORGE_REMOTE_BUILD_IDENTITY=json.dumps(build_identity),
            FORGE_REMOTE_BUILD_REVISION=build_identity["remote_commit"][:12],
            CARGO_TARGET_DIR=str(ROOT / "target"),
        )
        command(
            "cargo",
            "build",
            "--locked",
            "--no-default-features",
            "--features",
            "wasm-run-preview",
            "--bin",
            "forge-cad-remote",
            env=env,
        )
        editor = ROOT / "target/debug" / f"forge-cad-remote{suffix}"
    elif not editor.is_absolute() or not editor.is_file():
        raise ValueError("Missing exact integrated editor executable")
    editor_digest = digest(editor)
    actual_identity = json.loads(
        subprocess.check_output([str(editor), "--wasm-identity-json"], timeout=10)
    )
    if actual_identity != identity or digest(dynamic) != identity["identity"]["sha256"]:
        raise ValueError("Editor guest identity mismatch")
    validation = json.loads((OUTPUT / "validation-guest.json").read_text())
    unified_guest.verify_embedding(editor, dynamic, identity, validation)
    if os.name == "nt" and not integrated:
        if digest(LOCK) != before:
            raise ValueError("Qualification changed experimental lock")
        (OUTPUT / "wasm-cad-verification.json").write_text(
            json.dumps(
                {
                    "result": "passed",
                    "scope": "Windows actual private CAD and editor build identity only",
                    "desktop_publication": "not tested",
                    "historical_cases_abi": 4,
                    "private_report_sha256": digest(report),
                    "cases": expected,
                    "named_cases": named_cases,
                    "consumer_admission_cases": consumer_cases,
                    "generic_cases": generic_cases,
                    "catalog_cases": catalog_cases,
                    "project_cases": project_cases,
                    "native_parity_cases": parity_cases,
                    "host_graph": host_graph,
                    "editor_identity": identity,
                    "editor_sha256": digest(editor),
                    "consumer_sha256": digest(binary),
                    "experimental_lock_sha256": before,
                    "cli_sha256": digest(cli),
                },
                indent=2,
            ),
            encoding="utf-8",
        )
        return
    # Keep private qualification separate from actual desktop publication.
    desktops = [p for p in (ROOT / ".host").rglob(f"solidcraft{suffix}") if p.is_file()]
    gui_prefix = (
        [] if os.name == "nt" else ["xvfb-run", "-a", "-s", "-screen 0 1280x900x24"]
    )
    if len(desktops) != 1:
        raise ValueError("Expected one checksum-qualified desktop")
    publication_report = OUTPUT / "wasm-publication-results.json"
    publication_report.unlink(missing_ok=True)
    command(
        *gui_prefix,
        sys.executable,
        "-m",
        "remote_qualification.wasm_desktop",
        binary,
        dynamic,
        cli,
        desktops[0].resolve(),
        publication_report,
        timeout=260,
    )
    publication = json.loads(publication_report.read_text())
    publication_cases = PUBLICATION_CASES
    if (
        publication["result"] != "passed"
        or [r["case"] for r in publication["cases"]] != publication_cases
        or [r["published"] for r in publication["cases"]] != PUBLICATION_OUTCOMES
        or not all(r["original_preserved"] is True for r in publication["cases"])
    ):
        raise ValueError("Incomplete actual desktop publication evidence")
    editor_report = OUTPUT / "wasm-editor-results.json"
    editor_report.unlink(missing_ok=True)
    (OUTPUT / "wasm-editor.png").unlink(missing_ok=True)
    command(
        *gui_prefix,
        sys.executable,
        "-m",
        "remote_qualification.wasm_desktop",
        editor,
        dynamic,
        cli,
        desktops[0].resolve(),
        editor_report,
        "--editor",
        timeout=420,
    )
    editor_evidence = json.loads(editor_report.read_text())
    if (
        editor_evidence["result"] != "passed"
        or editor_evidence["cases"]
        != EDITOR_CASES + (AGENT_EDITOR_CASES if integrated else [])
        or editor_evidence.get("shared_runtime_reused") is not integrated
        or editor_evidence.get("project_ui")
        != {
            "settings_loaded": True,
            "explorer_loaded": True,
            "validation_requested": integrated,
        }
    ):
        raise ValueError("Incomplete actual editor Run or project UI qualification")
    verify_agent_editor(editor_evidence, integrated)
    verify_read_only_refresh(editor_evidence)
    if digest(LOCK) != before or digest(editor) != editor_digest:
        raise ValueError("Qualification changed experimental lock or exact editor")
    (OUTPUT / "wasm-cad-verification.json").write_text(
        json.dumps(
            {
                "result": "passed",
                "cases": expected,
                "platform": platform.system(),
                "build_identity": build_identity,
                "integrated": integrated,
                "historical_cases_abi": 4,
                "private_report_sha256": digest(report),
                "host_graph": host_graph,
                "named_reference": named_reference,
                "named_cases": named_cases,
                "consumer_admission_cases": consumer_cases,
                "generic_cases": generic_cases,
                "catalog_cases": catalog_cases,
                "project_cases": project_cases,
                "native_parity_cases": parity_cases,
                "publication_cases": publication_cases,
                "publication_report_sha256": digest(publication_report),
                "editor_report_sha256": digest(editor_report),
                "editor_sha256": editor_digest,
                "editor_screenshot_sha256": digest(OUTPUT / "wasm-editor.png"),
                "editor_identity": identity,
                "consumer_sha256": digest(binary),
                "experimental_lock_sha256": before,
                "cli_sha256": digest(cli),
            },
            indent=2,
        ),
        encoding="utf-8",
    )


def verify_read_only_refresh(editor: dict) -> None:
    """Both real catalog variants must carry completed inspection evidence."""
    rows = editor.get("catalog", [])
    if [r.get("height_mm") for r in rows] != [10, 15] or any(
        r.get("read_only_refresh") is not True for r in rows
    ):
        raise ValueError("Missing real read-only parameter refresh evidence")


def verify_integrated_preview(
    root: Path, binary: Path, build_identity: dict, system: str
) -> dict:
    """Reject packaging without real, exact-binary integrated WASM acceptance."""
    output = root / "build"
    proof = json.loads((output / "wasm-cad-verification.json").read_text())
    guest, expected, prepared_build = execution_identity(root)
    if (
        system not in {"Linux", "Windows"}
        or prepared_build != build_identity
        or proof.get("platform") != system
        or proof.get("build_identity") != build_identity
        or proof.get("result") != "passed"
        or proof.get("integrated") is not True
        or proof.get("editor_sha256") != digest(binary)
        or proof.get("editor_identity") != expected
        or proof.get("historical_cases_abi") != 4
        or proof.get("cases") != HISTORICAL_CASES
        or proof.get("project_cases") != PROJECT_CASES
        or proof.get("native_parity_cases") != native_cases.NATIVE_PARITY_CASES
        or proof.get("publication_cases") != PUBLICATION_CASES
        or proof.get("desktop_publication") == "not tested"
    ):
        raise ValueError("Missing or mismatched integrated WASM qualification")
    for filename, key in (
        ("wasm-cad-results.json", "private_report_sha256"),
        ("wasm-publication-results.json", "publication_report_sha256"),
        ("wasm-editor-results.json", "editor_report_sha256"),
        ("wasm-editor.png", "editor_screenshot_sha256"),
    ):
        if digest(output / filename) != proof.get(key):
            raise ValueError(f"WASM evidence changed: {filename}")
    private = json.loads((output / "wasm-cad-results.json").read_text())
    verify_unified_historical_results(private)
    verify_native_parity_results(private)
    if (
        private.get("result") != "passed"
        or [row["name"] for row in private["cases"]] != HISTORICAL_CASES
    ):
        raise ValueError("Incomplete unified private CAD evidence")
    publication = json.loads((output / "wasm-publication-results.json").read_text())
    editor = json.loads((output / "wasm-editor-results.json").read_text())
    if (
        publication.get("result") != "passed"
        or [r["case"] for r in publication["cases"]] != PUBLICATION_CASES
        or [r["published"] for r in publication["cases"]] != PUBLICATION_OUTCOMES
        or not all(r["original_preserved"] is True for r in publication["cases"])
        or editor.get("result") != "passed"
        or editor.get("cases") != EDITOR_CASES + AGENT_EDITOR_CASES
        or editor.get("shared_runtime_reused") is not True
        or editor.get("project_ui")
        != {
            "settings_loaded": True,
            "explorer_loaded": True,
            "validation_requested": True,
        }
        or not (output / "wasm-editor.png")
        .read_bytes()
        .startswith(b"\x89PNG\r\n\x1a\n")
    ):
        raise ValueError("Incomplete actual integrated editor or publication cases")
    verify_agent_editor(editor, True)
    verify_read_only_refresh(editor)
    embedded = json.loads(
        subprocess.check_output(
            [str(binary.resolve()), "--wasm-identity-json"], timeout=15
        )
    )
    if embedded != expected:
        raise ValueError("Packaged editor execution guest identity mismatch")
    validation = json.loads((output / "validation-guest.json").read_text())
    unified_guest.verify_embedding(binary, guest, expected, validation)
    return proof


def main() -> None:
    """Dispatch the explicit lock maintenance or real WASM CAD qualification command."""
    OUTPUT.mkdir(exist_ok=True)
    before = [digest(p) for p in PROTECTED]
    try:
        if sys.argv[1:] == ["lock"]:
            lock()
        elif sys.argv[1:] == ["refresh-lock"]:
            lock(refresh=True)
        elif len(sys.argv) in (3, 4) and sys.argv[1] == "test":
            editor = Path(sys.argv[3]) if len(sys.argv) == 4 else None
            test(Path(sys.argv[2]), editor)
        elif len(sys.argv) == 3 and sys.argv[1] == "private":
            test(Path(sys.argv[2]), private_only=True)
        else:
            raise ValueError(
                "Expected lock, refresh-lock, private <qualified CLI> "
                "or test <qualified CLI> [editor]"
            )
    finally:
        if [digest(p) for p in PROTECTED] != before:
            raise ValueError("Experimental action changed a protected lock")


def _git_blob(raw: bytes) -> str:
    """Hash exact bytes using the Git blob framing."""
    return hashlib.sha1(f"blob {len(raw)}".encode("ascii") + bytes(1) + raw).hexdigest()


if __name__ == "__main__":
    main()
