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
HOST = RUNTIME / "experiments/wasmtime-probe"
GUEST = RUNTIME / "experiments/wasm-forge-fixtures"
EXPERIMENT = ROOT / "experiments/wasm-cad"
OUTPUT = ROOT / "build"
LOCK = EXPERIMENT / "Cargo.lock"
PROTECTED = (ROOT / "Cargo.lock", RUNTIME / "Cargo.lock", HOST / "Cargo.lock", GUEST / "Cargo.lock")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def dependencies(path):
    return {(p["name"], p["version"], p.get("source"), p.get("checksum"))
            for p in tomllib.loads(path.read_text(encoding="utf-8"))["package"]
            if "source" in p}


def command(*args, env=None, timeout=1500):
    subprocess.run([str(a) for a in args], cwd=ROOT, env=env, check=True, timeout=timeout)


def lock():
    if LOCK.exists():
        raise ValueError("Experimental lock already exists; no implicit refresh")
    shutil.copyfile(HOST / "Cargo.lock", LOCK)
    for flags in ([],["--locked"]):
        subprocess.run(["cargo","metadata","--manifest-path",str(EXPERIMENT/"Cargo.toml"),
                        "--format-version","1",*flags],cwd=ROOT,check=True,timeout=600,
                       stdout=subprocess.DEVNULL)
    verify_lock()
    shutil.copyfile(LOCK, OUTPUT / "wasm-cad-Cargo.lock")
    encoded = base64.b64encode(LOCK.read_bytes()).decode("ascii")
    print("WASM_CAD_LOCK_BASE64_BEGIN")
    for start in range(0, len(encoded), 120):
        print(encoded[start:start+120])
    print("WASM_CAD_LOCK_BASE64_END", flush=True)


def verify_lock():
    missing = dependencies(HOST / "Cargo.lock") - dependencies(LOCK)
    if missing:
        raise ValueError(f"Shared host lock identities changed: {sorted(missing)}")


def test(cli):
    if not cli.is_absolute() or not cli.is_file():
        raise ValueError("Expected qualified native CLI")
    verify_lock()
    before = digest(LOCK)
    # The runner has independently built and qualified the shared module.
    proof = json.loads((RUNTIME / "build/staged-python-verification.json").read_text())
    module = RUNTIME / "build/forge_staged_python.wasm"
    if (proof["result"], proof["wat_cases"], proof["python_cases"], proof["guest_sha256"]) != (
            "passed", 18, 9, digest(module)):
        raise ValueError("Shared guest qualification mismatch")
    dynamic = RUNTIME / "build/forge_staged_source.wasm"
    dynamic_proof = json.loads((RUNTIME / "build/staged-source-verification.json").read_text())
    if (dynamic_proof["result"] != "passed" or dynamic_proof["guest_sha256"] != digest(dynamic)
            or dynamic_proof["cases"] != ["source-a", "source-b", "syntax-error", "caught-denial", "fresh-recovery"]
            or dynamic_proof.get("parameter_cases") != ["direct-reference", "bad-parameter-reply", "unknown-reference",
                "default-mode-denial", "parameter-fresh-recovery"]):
        raise ValueError("Shared dynamic guest qualification mismatch")
    target = ROOT / ".cache/wasm-cad-target"
    command("cargo", "build", "--locked", "--manifest-path", EXPERIMENT / "Cargo.toml",
            env=dict(os.environ, CARGO_TARGET_DIR=str(target)))
    binary = target / "debug/forge-wasm-cad-qualification"
    report = OUTPUT / "wasm-cad-results.json"
    report.unlink(missing_ok=True)
    command(binary, module, dynamic, cli, report, timeout=180)
    actual = json.loads(report.read_text())
    rows = actual["cases"]
    expected = ["actual-box", "caught-denial", "caught-excess", "syntax-error", "stale-binding", "fresh-recovery",
                "source-a", "source-b", "source-syntax-error", "source-caught-denial", "source-stale", "source-fresh-recovery",
                "source-symbolic-unsupported", "parametric-single", "parametric-multiple", "parametric-repeated",
                "parametric-unknown", "parametric-duplicate", "parametric-recovery"]
    if actual["result"] != "passed" or [r["name"] for r in rows] != expected:
        raise ValueError("Incomplete real CAD gate")
    if any(r["published"] is not False for r in rows):
        raise ValueError("Experimental gate must not publish")
    if [r["authorized"] for r in rows] != [True, False, False, False, False, True, True, True, False, False, False, True, False] + [False] * 6:
        raise ValueError("Unexpected authorization")
    parameter_rows = rows[-6:]
    if ([r["calls"] for r in parameter_rows] != [3, 5, 3, 1, 1, 3]
            or [r["delivered"] for r in parameter_rows] != [3, 5, 3, 1, 1, 3]
            or [r["failure"] for r in parameter_rows] != [None, None, None, "Policy", "Policy", None]):
        raise ValueError("Incomplete real parameter callback qualification")
    if digest(LOCK) != before:
        raise ValueError("Qualification changed experimental lock")
    (OUTPUT / "wasm-cad-verification.json").write_text(json.dumps({
        "result": "passed", "cases": expected, "shared_guest": proof, "shared_dynamic_guest": dynamic_proof,
        "consumer_sha256": digest(binary), "experimental_lock_sha256": before,
        "cli_sha256": digest(cli)}, indent=2), encoding="utf-8")


def main():
    OUTPUT.mkdir(exist_ok=True)
    before = [digest(p) for p in PROTECTED]
    try:
        if sys.argv[1:] == ["lock"]:
            lock()
        elif len(sys.argv) == 3 and sys.argv[1] == "test":
            test(Path(sys.argv[2]))
        else:
            raise ValueError("Expected lock or test <qualified CLI>")
    finally:
        if [digest(p) for p in PROTECTED] != before:
            raise ValueError("Experimental action changed a protected lock")


if __name__ == "__main__":
    main()
