# Share validation build inputs across profiles (#151)

Measured Linux run 47228442677 spent about 16 minutes provisioning,
not compiling, due to slow Mesa downloads. Another independent UI
gate missed the validation-worker cache despite the full lane using
the same runtime. This first slice addresses cache duplication only.

Use one optional shared cache group keyed by immutable runtime revision,
Rust version, OS, architecture, path inventory and schema name, independent
of ui/full profile. No prefix fallback across incompatible identities.
Cache Cargo targets and verified content-addressed source blobs only.
The pinned worker controller still compiles, verifies exact source and
locks, runs worker qualification, and the paired Remote acceptance runs.
No saved qualification report or packaged worker is restored as proof.
Retain existing ordinary cache, all GUI dependencies and tests.
Measure new cold/warm validation and preview runs; do not claim a timing
improvement before measured. Runtime companion #69 keeps the generic
composite action identical and has no configured shared cache.

2026-12-04 — Cold validation-cross 47287283921 passed on both platforms
at 396c1427. Both shared keys were initially absent; Linux worker prep
07:13:00–07:17:52 UTC (~292 s), Windows 07:12:42–07:19:25 (~403 s).
Both saved their exact shared cache. The runtime companion #70 passed
fast 47287291136. Reconcile merged #124 and exercise assistant-preview
(full lane) on this same PR to measure actual cross-lane cache reuse and
retain complete portable preview qualification. GitHub PR caches are
scoped to the PR; dev must populate its own cache once after merge.
No Mesa package or runner image change in this slice.

2026-12-04 — Warm assistant-preview qualification at exact head `1d4853585784c57b7257d834245c239721c04e2a`, [47290582256](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47290582256), passed Linux job 144897799786 and Windows 144897799841. Logs confirm hits on the same exact shared-inputs cache in the full profile, all 11 serial validation cases re-executed, paired validation acceptance and portable preview packaging succeeded. Previous reported preparation measurements ~38 s Linux and ~77 s Windows (cold ~292/~403 s); not total CI wall time. No cached evidence or tests skipped by this cache change. The companion runtime exact fast gate 47289839682 passed; generic composite action bytes verified identical (blob 1620e4558a2cbef7d90dbe0c7df45cb38047c2dc). Restore fast selection; preserve independent Mesa provisioning investigation. New modular runtime design #157 may later retire this particular worker cache; this change remains useful for current previews.

2026-12-07 — Separate fail-earlier follow-up after the S117 integrated failure (run 47856021938): Linux spent 537.858 s and Windows 936.047 s on validation worker, Forge and WASM guest preparation before running the cheap core/stub tests (13.485 s / 18.891 s). This contradicts the documented gate order. Prepend the existing stub action to the eight paired validation, linked validation, Assistant and integrated preview profiles. The resolver already deduplicates transitive dependencies; the new regression requires the identical action inventory and relative non-core action order, with validate, prepare-runtime, dependencies, unit and stub first. Preserve existing profiles, runners, cache lanes, exact pinned sources, full real CAD/GUI acceptance and packaging. This reduces the time to detect cheap failures, not the time of a successful complete build by itself. Independent graph check passed for all eight profiles; full repository test/CI qualification pending. Prepare separately from active S117 PR #277; reconcile against its accepted DEV tree before integration.

2026-12-07 — Prepared a second small #151 slice on the same separate branch: use the existing upstream wasmtime-staged-combined profile instead of starting the fixed and dynamic guest controllers separately. Verified the exact profile, common dependency graph and CLI behavior at both accepted Runtime revisions (S110 e5556352 and S117 09179e82): validate -> prepare-forge -> wasmtime-staged-python-build -> wasmtime-staged-source-build. Both actual guest actions remain, and the downstream Remote private/owner/editor/package gates are untouched. Retain the fresh nested report, including both independent action times and failure evidence, with the combined command log; reject missing, partial or failed reports. No new cache, runner, guest permission, lock or product behavior. The focused regression covers one invocation, both gates and timings, stale/missing/partial/red reports and subprocess failure. Actual complete CI and measured timing comparison are still required; no claimed build speedup. Do not disturb active S117 qualification.
