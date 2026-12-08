# First exact shared native/WASM parity fixtures (#299)

Use the verification-owned native_cases inventory (#291) for the existing literal box and two diagnostic fixtures. The existing controller writes the exact selected source/expectations as a test-only JSON file and passes it to the existing Rust harness. Reuse its compiled product Runtime and existing reviewed grant; no new model schemas or production authority. Preserve all 44 regression cases. The new separate 3/24 slice checks stdout, guest body identity, analytic volume/closed body in independently reopened native geometry using the same volume and measurement helpers as the native gate, exact diagnostic codes, no delivered callbacks for negative cases, no publication and verified cleanup. The report retains the exact fixture and is hash-bound by the package guard. Unit tests reject changed fixture source, missing/extra cases, wrong geometry, diagnostics and publication. Remaining 21 native cases and parameter transactions are not qualified through WASM.

Qualification: existing Linux private gate first; final cross-platform integrated preview after reconciliation. No dependency, lock, Runtime, CBPF or production permission changes.

- Initial Linux private gate 48044515610 failed Ruff formatting (two line wraps). Applied the exact formatter diff; no test or gate bypass.
