"""Explicit experimental lock maintenance and actual shared WASM/CAD qualification."""
import base64
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib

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

PUBLICATION_CASES = ["source-stale", "permission-revoked", "wrong-owner", "owner-lost", "desktop-stale", "publish",
                     "job-publish", "job-denied", "job-owner-lost"]
EDITOR_CASES = ["local-box", "remote-denied", "unsupported-no-publication", "local-recovery",
                "local-catalog-box", "local-catalog-height-variant", "local-csg-original",
                "local-csg-size-variant", "local-csg-foreign-target", "local-csg-recovery"]
WINDOWS_EDITOR_CASES = ["local-close-cancelled-publication", "local-close-recovery"]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def dependencies(path):
    return {(p["name"], p["version"], p.get("source"), p.get("checksum"))
            for p in tomllib.loads(path.read_text(encoding="utf-8"))["package"]
            if "source" in p}


def command(*args, env=None, timeout=1500):
    subprocess.run([str(a) for a in args], cwd=ROOT, env=env, check=True, timeout=timeout)


def lock(*, refresh=False):
    if LOCK.exists() and not refresh:
        raise ValueError("Experimental lock already exists; no implicit refresh")
    if refresh and not LOCK.is_file():
        raise ValueError("Explicit refresh requires an existing experimental lock")
    previous = LOCK.read_bytes() if refresh else None
    try:
        # Seed from the qualified upstream lock, never from a manually combined graph.
        shutil.copyfile(RUNTIME / "Cargo.lock", LOCK)
        for flags in ([],["--locked"]):
            subprocess.run(["cargo","metadata","--manifest-path",str(QUALIFICATION/"Cargo.toml"),
                            "--format-version","1",*flags],cwd=ROOT,check=True,timeout=600,
                           stdout=subprocess.DEVNULL)
        verify_lock()
        shutil.copyfile(LOCK, OUTPUT / "wasm-cad-Cargo.lock")
        encoded = base64.b64encode(LOCK.read_bytes()).decode("ascii")
        print("WASM_CAD_LOCK_BASE64_BEGIN")
        for start in range(0, len(encoded), 120):
            print(encoded[start:start+120])
        print("WASM_CAD_LOCK_BASE64_END", flush=True)
    except BaseException:
        if previous is None:
            LOCK.unlink(missing_ok=True)
        else:
            LOCK.write_bytes(previous)
        raise


def verify_lock():
    # The consolidated lock also contains native/guest-only dependencies.
    # Compare the actual reachable host graph, not the whole upstream workspace.
    revision = subprocess.check_output(["git", "-C", str(RUNTIME), "rev-parse", "HEAD"],
                                       text=True, timeout=30).strip()
    spec = tomllib.loads((QUALIFICATION / "Cargo.toml").read_text(encoding="utf-8"))["dependencies"][HOST_PACKAGE]
    if spec.get("git") != RUNTIME_URL or spec.get("rev") != revision or "path" in spec:
        raise ValueError("Host Git dependency differs from the exact Runtime checkout")
    source = f"git+{RUNTIME_URL}?rev={revision}#{revision}"
    target = next(line.split(": ", 1)[1] for line in subprocess.check_output(
        ["rustc", "-vV"], text=True, timeout=30).splitlines() if line.startswith("host: "))
    def metadata(manifest, *flags):
        return json.loads(subprocess.check_output(
            ["cargo", "metadata", "--locked", "--format-version", "1",
             "--manifest-path", str(manifest), "--filter-platform", target,
             "--no-default-features", *flags], cwd=ROOT, timeout=600))
    upstream = host_identities(metadata(HOST / "Cargo.toml", "--features", "staged-abi"),
                               RUNTIME / "Cargo.lock", None)
    actual = host_identities(metadata(QUALIFICATION / "Cargo.toml"), LOCK, source)
    graph = compare_host_graphs(upstream, actual)
    accepted = dependencies(ROOT / "Cargo.lock") | dependencies(RUNTIME / "Cargo.lock")
    extra = {row for row in dependencies(LOCK) if row[2] != source} - accepted
    if extra:
        raise ValueError(f"Unaccepted qualification lock identities: {sorted(extra)}")
    print(f"Locked host graph: {graph}", flush=True)
    return graph


def compare_host_graphs(upstream, actual):
    """Admit only qualified identities; workspace feature union can add unused edges."""
    if not actual or not actual <= upstream:
        raise ValueError(f"Unaccepted host graph identities: {sorted(actual - upstream)}")
    return {"actual_packages": len(actual), "workspace_packages": len(upstream),
            "workspace_only": [list(row) for row in sorted(upstream - actual)]}


def host_identities(metadata, lock, source):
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


def verify_named_reference():
    """Consumer's independently reviewed literal policy; upstream only binds schema provenance."""
    folder = CONTRACTS
    upstream = json.loads((HOST / "contracts/solidcraft-0.54.1.json").read_text(encoding="utf-8"))
    manifest_path = folder / "manifest.json"
    raw = manifest_path.read_bytes()
    blob = hashlib.sha1(f"blob {len(raw)}".encode("ascii") + bytes(1) + raw).hexdigest()
    if blob != "3237d2647d485cc23cc6e9037b3aa8370c5a21c0":
        raise ValueError("Consumer literal manifest differs from reviewed policy")
    manifest = json.loads(raw)
    for key in ("schema", "backend_version", "reference_revision", "registry_sha256"):
        if manifest[key] != upstream[key]:
            raise ValueError("Reviewed schema provenance differs from pinned Runtime reference")
    # Newer compatibility Runtime may grant more operations. That is not our grant.
    for name, row in manifest["commands"].items():
        if any(row[key] != upstream["commands"].get(name, {}).get(key) for key in ("blob", "bytes")):
            raise ValueError("Reviewed schema provenance differs from pinned Runtime reference")
    expected = {"manifest.json"}
    for name, row in manifest["commands"].items():
        filename = name + ".json"
        expected.add(filename)
        raw = (folder / filename).read_bytes()
        blob = hashlib.sha1(f"blob {len(raw)}".encode("ascii") + bytes(1) + raw).hexdigest()
        if len(raw) != row["bytes"] or blob != row["blob"]:
            raise ValueError(f"Named schema record differs from reviewed blob: {name}")
    if {p.name for p in folder.iterdir()} != expected:
        raise ValueError("Unexpected named reference inventory")
    return {"reference_revision": manifest["reference_revision"],
            "reviewed_registry_sha256": manifest["registry_sha256"],
            "manifest_sha256": digest(manifest_path),
            "records": {name: row["blob"] for name, row in manifest["commands"].items()}}


def verify_named_results(actual):
    expected = ["named-box", "named-sphere", "named-mixed", "named-denied", "named-duplicate",
                "named-partial-denial", "named-foreign-body", "named-malformed-reply",
                "named-foreign-measure", "named-peer-error", "named-fresh-recovery"]
    rows = actual["named_cases"]
    if [r["name"] for r in rows] != expected:
        raise ValueError("Incomplete real named CAD gate")
    for row in rows:
        native = row["native"]
        if (row["published"] is not False or native["published"] is not False
                or native["backend"]["live_selected_schemas_matched"] is not True
                or native["stage"]["cleanup_verified"] is not True):
            raise ValueError("Named stage evidence incomplete")
        if row["finished"]:
            if (row["failure"] is not None or native["saved_file_unchanged"] is not True
                    or native["reopen"]["cleanup_verified"] is not True or native["saved_bytes"] <= 0):
                raise ValueError("Named reopen evidence incomplete")
        elif native["saved"] is not False:
            raise ValueError("Denied named run saved a model")
    return expected


def verify_editor_reference():
    editor_contract = ROOT / "src/wasm_editor_contract"
    catalog_contract = ROOT / "tests/fixtures/catalog/simple-box"
    # Exact union of the already reviewed Simple Box and CSG fixture grants.
    simple_raw = (catalog_contract / "manifest.json").read_bytes()
    if hashlib.sha1(f"blob {len(simple_raw)}".encode("ascii") + bytes(1) + simple_raw).hexdigest() != "37537db8eae89fba410725567cfc0ad40325b754":
        raise ValueError("Simple Box grant differs from reviewed policy")
    simple = json.loads(simple_raw)
    csg_folder = ROOT / "tests/fixtures/catalog/csg-cube"
    csg = json.loads((csg_folder / "manifest.json").read_bytes())
    expected = json.loads((csg_folder / "manifest.json").read_bytes())
    for name in ("solid.box", "solid.sphere"):
        expected["commands"][name]["variants"] = [
            {"transition": "create", "operation": "new", "fields": fields}
            for fields in simple["commands"][name]["variants"]
        ] + csg["commands"][name]["variants"]
    if json.loads((editor_contract / "manifest.json").read_bytes()) != expected:
        raise ValueError("Editor grant differs from exact reviewed catalog union")
    for filename, folder in (("parameters.add.json", catalog_contract),
                             ("solid.cylinder.json", csg_folder), ("solid.combine.json", csg_folder)):
        if (editor_contract / filename).read_bytes() != (folder / filename).read_bytes():
            raise ValueError(f"Editor schema differs from qualified catalog: {filename}")
    if {p.name for p in editor_contract.iterdir()} != {
            "manifest.json", "parameters.add.json", "solid.cylinder.json", "solid.combine.json"}:
        raise ValueError("Unexpected editor grant inventory")


def verify_generic_results(actual):
    generic_cases = ["generic-box", "generic-sphere", "generic-mixed", "generic-caught-denial",
                     "generic-malformed-json", "generic-partial-denial", "generic-fresh-recovery"]
    generic_rows = actual["generic_cases"]
    if ([r["name"] for r in generic_rows] != generic_cases
            or [r["metrics"]["status"] for r in generic_rows] !=
                ["completed", "completed", "completed", "denied", "invalid_transport", "denied", "completed"]
            or any(r["published"] is not False or r["native"]["published"] is not False
                   or r["native"]["stage"]["cleanup_verified"] is not True
                   or r["metrics"]["sink_failed"] or r["metrics"]["events_dropped"] for r in generic_rows)
            or any(r["native"]["saved"] is not False for r in generic_rows[3:6])
            or any(r["native"]["saved_file_unchanged"] is not True for r in generic_rows[:3] + generic_rows[6:])):
        raise ValueError("Incomplete real generic Runtime CAD evidence")
    catalog_folder = ROOT / "tests/fixtures/catalog/simple-box"
    for filename, expected_blob in (
            ("model.py", "d58d426169eb430bbebcdaeb6723f90d7a8b1881"),
            ("solidcraft.json", "35893c5e6f178a75a2c476a9f0c62ef845707172"),
            ("parameters.add.json", "57fb73276271b4ad2b8a129955b69d163c917780")):
        raw = (catalog_folder / filename).read_bytes()
        if hashlib.sha1(f"blob {len(raw)}".encode("ascii") + bytes(1) + raw).hexdigest() != expected_blob:
            raise ValueError(f"Exact catalog fixture identity changed: {filename}")
    catalog_cases = ["catalog-simple-box", "catalog-height-variant", "catalog-duplicate-declaration",
                     "catalog-unknown-reference", "catalog-unsupported-expression", "catalog-fresh-recovery"]
    catalog_rows = actual["catalog_cases"]
    if ([r["name"] for r in catalog_rows] != catalog_cases
            or [r["metrics"]["status"] for r in catalog_rows] !=
                ["completed", "completed", "denied", "denied", "denied", "completed"]
            or [r["metrics"]["delivered"] for r in catalog_rows] != [5, 5, 1, 0, 1, 5]
            or any(r["published"] is not False or r["native"]["published"] is not False
                   or r["native"]["stage"]["cleanup_verified"] is not True
                   or r["metrics"]["sink_failed"] or r["metrics"]["events_dropped"] for r in catalog_rows)
            or any(r["native"]["saved"] is not False for r in catalog_rows[2:5])
            or any(r["native"]["saved_file_unchanged"] is not True for r in catalog_rows[:2] + catalog_rows[5:])):
        raise ValueError("Incomplete authored catalog Runtime evidence")
    csg_folder = ROOT / "tests/fixtures/catalog/csg-cube"
    for filename, expected_blob in (
            ("model.py", "258e3ac5051fe4773d5c1395245394b26983a890"),
            ("solidcraft.json", "3fcf60cc3a2f7022fbba8a205c1012627023579a"),
            ("measurements.json", "9b782ce543ba9c3a6ae695c6b288d1099ac93996"),
            ("parameter-verification.json", "a59679fd9ac6b1b813b998bc6a76eee8d1ca795f"),
            ("manifest.json", "42bf419be1c6b13a85a3338ab2d6b4fa9e03bc31"),
            ("solid.cylinder.json", "ac06632cf4f1eb60fe2aeabc172902f175636f8d"),
            ("solid.combine.json", "f7d8ba96b8fb1cd26408232ec6b2275baa2a1160")):
        raw = (csg_folder / filename).read_bytes()
        if hashlib.sha1(f"blob {len(raw)}".encode("ascii") + bytes(1) + raw).hexdigest() != expected_blob:
            raise ValueError(f"Exact CSG fixture identity changed: {filename}")
    csg_cases = ["csg-original", "csg-size-variant", "csg-foreign-target", "csg-duplicate-tools", "csg-fresh-recovery"]
    csg_rows = actual["csg_catalog_cases"]
    if ([r["name"] for r in csg_rows] != csg_cases
            or [r["metrics"]["status"] for r in csg_rows] != ["completed", "completed", "denied", "denied", "completed"]
            or [r["metrics"]["delivered"] for r in csg_rows] != [8, 8, 1, 2, 8]
            or any(r["published"] is not False or r["native"]["published"] is not False
                   or r["native"]["stage"]["cleanup_verified"] is not True
                   or r["metrics"]["sink_failed"] or r["metrics"]["events_dropped"] for r in csg_rows)
            or any(r["native"]["saved"] is not False for r in csg_rows[2:4])
            or any(r["native"]["saved_file_unchanged"] is not True for r in csg_rows[:2] + csg_rows[4:])):
        raise ValueError("Incomplete authored CSG Runtime evidence")
    return generic_cases, catalog_cases, csg_cases


def execution_identity(dynamic):
    # Bind the actual public execution guest to the exact qualified checkout.
    # Require the manifest's full pinned identity and actual module/lock digest.
    build_identity = json.loads((OUTPUT / "build-identity.json").read_text())
    identity = json.loads((RUNTIME / "build/execution-guest.json").read_text())
    if (identity["schema"] != 1 or identity["guest"] != dynamic.name
            or identity["identity"] != {"runtime_revision": build_identity["runtime"]["revision"],
                                        "forge_revision": build_identity["forge"]["revision"],
                                        "sha256": digest(dynamic), "abi": 1}
            or identity["lock_sha256"] != digest(RUNTIME / "Cargo.lock")):
        raise ValueError("Public execution guest identity mismatch")
    identity["forge_step"] = build_identity["forge"]["step"]
    return build_identity, identity


def test_generic_private(cli):
    """Same public Runtime CAD cases as the full Linux gate, without GUI/legacy ABI execution.

    The Runtime's independent public Git consumer gate is built on this platform.
    No publication, no GUI or portable preview claim. Full Linux gate stays required.
    """
    if not cli.is_absolute() or not cli.is_file():
        raise ValueError("Expected qualified native CLI")
    host_graph = verify_lock()
    named_reference = verify_named_reference()
    verify_editor_reference()
    before = digest(LOCK)
    dynamic = RUNTIME / "build/forge_staged_source.wasm"
    build_identity, identity = execution_identity(dynamic)
    proof = json.loads((RUNTIME / "build/git-consumer.json").read_text(encoding="utf-8"))
    execution = json.loads((RUNTIME / "build/execution-consumer.json").read_text(encoding="utf-8"))
    expected = [
        ("generic-roundtrip", "completed", 3, 3),
        ("consumer-denied", "denied", 1, 0),
        ("malformed-json", "invalid_transport", 0, 0),
        ("handler-timeout", "timeout", 1, 0),
        ("late-handler", "timeout", 1, 0),
        ("large-reply", "limit_exceeded", 1, 0),
        ("call-quota", "limit_exceeded", 4, 4),
        ("invalid-source", "invalid_request", 0, 0),
        ("fresh-recovery", "completed", 3, 3),
    ]
    if (proof["result"] != "passed" or proof["runtime_revision"] != identity["identity"]["runtime_revision"]
            or proof["workspace_lock_sha256"] != identity["lock_sha256"] or proof["execution_cases"] != 9
            or execution["result"] != "passed" or execution["probe_recovery"] is not True
            or execution["guest_sha256"] != identity["identity"]["sha256"]
            or [(r["name"], r["status"], r["dispatched"], r["delivered"])
                for r in execution["cases"]] != expected):
        raise ValueError("Independent public Runtime consumer proof mismatch")
    target = ROOT / ".cache/wasm-cad-target"
    command("cargo", "build", "--locked", "--manifest-path", QUALIFICATION / "Cargo.toml",
            env=dict(os.environ, CARGO_TARGET_DIR=str(target)))
    binary = target / "debug" / ("forge-wasm-cad-qualification.exe" if os.name == "nt" else "forge-wasm-cad-qualification")
    report = OUTPUT / "wasm-generic-private-results.json"
    verification = OUTPUT / "wasm-generic-private-verification.json"
    for path in (report, verification):
        path.unlink(missing_ok=True)
    command(binary, "--generic-private", dynamic, cli, report, timeout=300)
    actual = json.loads(report.read_text(encoding="utf-8"))
    if actual["result"] != "passed" or actual["scope"] != "public Runtime private CAD; no publication":
        raise ValueError("Incomplete public Runtime private CAD gate")
    generic_cases, catalog_cases, csg_cases = verify_generic_results(actual)
    if digest(LOCK) != before or digest(dynamic) != identity["identity"]["sha256"]:
        raise ValueError("Qualification changed locked inputs")
    verification.write_text(json.dumps({
        "result": "passed", "scope": actual["scope"], "platform": sys.platform,
        "build_identity": build_identity, "identity": identity, "host_graph": host_graph,
        "named_reference": named_reference, "runtime_consumer": proof,
        "generic_cases": generic_cases, "catalog_cases": catalog_cases, "csg_catalog_cases": csg_cases,
        "report_sha256": digest(report), "consumer_sha256": digest(binary),
        "experimental_lock_sha256": before, "cli_sha256": digest(cli),
    }, indent=2), encoding="utf-8")


def test(cli):
    if not cli.is_absolute() or not cli.is_file():
        raise ValueError("Expected qualified native CLI")
    host_graph = verify_lock()
    named_reference = verify_named_reference()
    verify_editor_reference()
    before = digest(LOCK)
    # The runner has independently built and qualified the shared module.
    proof = json.loads((RUNTIME / "build/staged-python-verification.json").read_text())
    module = RUNTIME / "build/forge_staged_python.wasm"
    if (proof["result"], proof["wat_cases"], proof["python_cases"], proof["guest_sha256"]) != (
            "passed", 25, 9, digest(module)):
        raise ValueError("Shared guest qualification mismatch")
    if proof.get("lock_sha256") != [digest(RUNTIME / "Cargo.lock")]:
        raise ValueError("Shared guest lock identity mismatch")
    dynamic = RUNTIME / "build/forge_staged_source.wasm"
    dynamic_proof = json.loads((RUNTIME / "build/staged-source-verification.json").read_text())
    if (dynamic_proof["result"] != "passed" or dynamic_proof["guest_sha256"] != digest(dynamic)
            or dynamic_proof["cases"] != ["source-a", "source-b", "syntax-error", "caught-denial", "fresh-recovery"]
            or dynamic_proof.get("lock_sha256") != [digest(RUNTIME / "Cargo.lock")]
            or dynamic_proof.get("named_cases") != ["named-box", "named-sphere", "named-denied",
                "named-duplicate", "named-foreign-body", "named-malformed-reply", "named-foreign-measure",
                "named-host-failure", "named-fresh-recovery", "named-mixed", "named-length-mixed",
                "named-length-bad-ack", "named-length-unknown", "named-length-expression", "named-length-recovery"]
            or dynamic_proof.get("named_backend_mismatch_denied") is not True
            or dynamic_proof.get("parameter_cases") != ["direct-reference", "bad-parameter-reply", "unknown-reference",
                "default-mode-denial", "parameter-fresh-recovery"]
            or dynamic_proof.get("hole_cases") != ["four-countersinks", "simple-hole", "edge-denied",
                "overlap-denied", "default-hole-denied", "hole-fresh-recovery"]):
        raise ValueError("Shared dynamic guest qualification mismatch")
    build_identity, identity = execution_identity(dynamic)
    target = ROOT / ".cache/wasm-cad-target"
    command("cargo", "build", "--locked", "--manifest-path", QUALIFICATION / "Cargo.toml",
            env=dict(os.environ, CARGO_TARGET_DIR=str(target)))
    binary = target / "debug/forge-wasm-cad-qualification"
    report = OUTPUT / "wasm-cad-results.json"
    report.unlink(missing_ok=True)
    command(binary, module, dynamic, cli, report, timeout=180)
    actual = json.loads(report.read_text())
    rows = actual["cases"]
    expected = ["actual-box", "caught-denial", "caught-excess", "syntax-error", "stale-binding", "fresh-recovery",
                "source-a", "source-b", "source-syntax-error", "source-caught-denial", "source-stale", "source-fresh-recovery",
                "source-symbolic-unsupported"]
    if actual["result"] != "passed" or [r["name"] for r in rows] != expected:
        raise ValueError("Incomplete real CAD gate")
    if any(r["published"] is not False for r in rows):
        raise ValueError("Experimental gate must not publish")
    if [r["authorized"] for r in rows] != [True, False, False, False, False, True, True, True, False, False, False, True, False]:
        raise ValueError("Unexpected authorization")
    named_cases = verify_named_results(actual)
    consumer_cases = ["unknown-before-create", "unknown-after-create", "duplicate-body", "fresh-recovery"]
    consumer_rows = actual["consumer_admission_cases"]
    if ([r["name"] for r in consumer_rows] != consumer_cases
            or any(r["published"] is not False for r in consumer_rows)
            or any(r["native"]["saved"] is not False for r in consumer_rows[:-1])
            or consumer_rows[-1]["native"]["geometry"]["body_count"] != 1):
        raise ValueError("Incomplete independent consumer admission evidence")
    generic_cases, catalog_cases, csg_cases = verify_generic_results(actual)
    desktop_evidence = qualify_desktop(cli, dynamic, binary, build_identity, identity)
    if digest(LOCK) != before:
        raise ValueError("Qualification changed experimental lock")
    (OUTPUT / "wasm-cad-verification.json").write_text(json.dumps({
        "result": "passed", "cases": expected, "shared_guest": proof, "shared_dynamic_guest": dynamic_proof,
        "host_graph": host_graph, "named_reference": named_reference, "named_cases": named_cases, "consumer_admission_cases": consumer_cases, "generic_cases": generic_cases, "catalog_cases": catalog_cases, "csg_catalog_cases": csg_cases,
        **desktop_evidence,
        "consumer_sha256": digest(binary), "experimental_lock_sha256": before,
        "cli_sha256": digest(cli)}, indent=2), encoding="utf-8")


def qualify_desktop(cli, dynamic, binary, build_identity, identity):
    # Keep private qualification separate from actual desktop publication.
    windows = os.name == "nt"
    desktop_name = "solidcraft.exe" if windows else "solidcraft"
    desktops = [p for p in (ROOT / ".host").rglob(desktop_name) if p.is_file()]
    if len(desktops) != 1:
        raise ValueError("Expected one checksum-qualified desktop")
    publication_report = OUTPUT / "wasm-publication-results.json"
    publication_report.unlink(missing_ok=True)
    launcher = [] if windows else ["xvfb-run", "-a", "-s", "-screen 0 1280x900x24"]
    command(*launcher, sys.executable,
            QUALIFICATION / "desktop.py", binary, dynamic, cli, desktops[0].resolve(),
            publication_report, timeout=260)
    publication = json.loads(publication_report.read_text())
    publication_cases = PUBLICATION_CASES
    if (publication["result"] != "passed" or [r["case"] for r in publication["cases"]] != publication_cases
            or [r["published"] for r in publication["cases"]] != [False, False, False, False, False, True, True, False, False]
            or not all(r["original_preserved"] is True for r in publication["cases"])):
        raise ValueError("Incomplete actual desktop publication evidence")
    # Build the opt-in editor against the very same qualified guest, not a second guest build.
    env = dict(os.environ, FORGE_REMOTE_STAGED_GUEST=str(dynamic.resolve()),
               FORGE_REMOTE_STAGED_IDENTITY=json.dumps(identity),
               FORGE_REMOTE_BUILD_IDENTITY=json.dumps(build_identity),
               FORGE_REMOTE_BUILD_REVISION=build_identity["remote_commit"][:12],
               CARGO_TARGET_DIR=str(ROOT / "target"))
    command("cargo", "build", "--locked", "--no-default-features", "--features",
            "wasm-run-preview", "--bin", "forge-cad-remote", env=env)
    editor = ROOT / "target/debug" / ("forge-cad-remote.exe" if windows else "forge-cad-remote")
    actual_identity = json.loads(subprocess.check_output([str(editor), "--wasm-identity-json"], timeout=10))
    if actual_identity != identity or digest(dynamic) != identity["identity"]["sha256"]:
        raise ValueError("Editor guest identity mismatch")
    editor_report = OUTPUT / "wasm-editor-results.json"
    editor_report.unlink(missing_ok=True)
    command(*launcher, sys.executable,
            QUALIFICATION / "desktop.py", editor, dynamic, cli, desktops[0].resolve(),
            editor_report, "--editor", timeout=300)
    editor_evidence = json.loads(editor_report.read_text())
    editor_cases = EDITOR_CASES + (WINDOWS_EDITOR_CASES if windows else [])
    if editor_evidence["result"] != "passed" or editor_evidence["cases"] != editor_cases:
        raise ValueError("Incomplete actual editor Run qualification")
    return {
        "publication_cases": publication_cases, "publication_report_sha256": digest(publication_report),
        "editor_report_sha256": digest(editor_report), "editor_sha256": digest(editor), "editor_identity": identity,
        "editor_cases": editor_cases,
    }


def test_windows_editor(cli):
    if os.name != "nt":
        raise ValueError("Windows editor gate requires Windows")
    before = digest(LOCK)
    dynamic = RUNTIME / "build/forge_staged_source.wasm"
    build_identity, identity = execution_identity(dynamic)
    binary = ROOT / ".cache/wasm-cad-target/debug/forge-wasm-cad-qualification.exe"
    private_report = OUTPUT / "wasm-generic-private-results.json"
    private_verification = OUTPUT / "wasm-generic-private-verification.json"
    proof = json.loads(private_verification.read_text(encoding="utf-8"))
    actual = json.loads(private_report.read_text(encoding="utf-8"))
    cases = verify_generic_results(actual)
    if (proof["result"] != "passed" or proof["platform"] != "win32"
            or proof["scope"] != "public Runtime private CAD; no publication"
            or actual["result"] != "passed"
            or proof["build_identity"] != build_identity or proof["identity"] != identity
            or proof["consumer_sha256"] != digest(binary) or proof["cli_sha256"] != digest(cli)
            or proof["experimental_lock_sha256"] != before or proof["report_sha256"] != digest(private_report)
            or (proof["generic_cases"], proof["catalog_cases"], proof["csg_catalog_cases"]) != cases):
        raise ValueError("Windows desktop requires the exact successful private CAD gate")
    report = OUTPUT / "wasm-windows-editor-verification.json"
    report.unlink(missing_ok=True)
    evidence = qualify_desktop(cli, dynamic, binary, build_identity, identity)
    if before != digest(LOCK) or digest(dynamic) != identity["identity"]["sha256"]:
        raise ValueError("Windows editor changed qualified inputs")
    report.write_text(json.dumps({
        "result": "passed", "scope": "actual Windows owner publication and local editor; no package",
        "build_identity": build_identity, "private_verification_sha256": digest(private_verification),
        "cli_sha256": digest(cli), "consumer_sha256": digest(binary),
        "experimental_lock_sha256": before, **evidence,
    }, indent=2), encoding="utf-8")


def main():
    OUTPUT.mkdir(exist_ok=True)
    before = [digest(p) for p in PROTECTED]
    try:
        if sys.argv[1:] == ["lock"]:
            lock()
        elif sys.argv[1:] == ["refresh-lock"]:
            lock(refresh=True)
        elif len(sys.argv) == 3 and sys.argv[1] == "test":
            test(Path(sys.argv[2]))
        elif len(sys.argv) == 3 and sys.argv[1] == "test-generic-private":
            test_generic_private(Path(sys.argv[2]))
        elif len(sys.argv) == 3 and sys.argv[1] == "test-windows-editor":
            test_windows_editor(Path(sys.argv[2]))
        else:
            raise ValueError("Expected lock, refresh-lock, test, test-generic-private or test-windows-editor <qualified CLI>")
    finally:
        if [digest(p) for p in PROTECTED] != before:
            raise ValueError("Experimental action changed a protected lock")


if __name__ == "__main__":
    main()
