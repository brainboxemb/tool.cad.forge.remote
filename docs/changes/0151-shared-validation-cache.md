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
