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
