# Relocate real WASM/CAD regression harness (#184)

Related #179/#165/#181. Move the three original files from experiments/wasm-cad to tests/wasm-cad using identical Git blobs. They are an actual real-CAD qualification harness with 13 cases and an independent lock, not a second production runtime. Update controller and Rust-cache workspace paths, add test-only scope guard and usage note. Root product lock and runtime pin unchanged. No shape-specific extensions or publication permission. Existing native/Assistant gates and the complete WASM fixture inventory remain unchanged.

Acceptance: prove the byte-identical relocated blobs, actual Linux wasm-cad gate (all 13 real cases plus existing bounded adapter, shared fixed/dynamic guest and rollback checks), final fast. After Runtime #95 public library acceptance, replace the old pinned experimental dependency with the generic public host and consolidate locks if compatible. Historical source and evidence remain in Git; do not merge an abandoned experiments directory into main.

## Qualification

Actual Linux wasm-cad [47324453347](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47324453347) passed at exact head `90084fd684c911a5169d59154f841b454ca755e1`, verify 545s. All thirteen real cases and the existing shared ABI/adapter gates retained. Three relocated manifest/lock/source Git blob identities unchanged. Reconcile independently qualified #187 presentation-only changes, restore fast; integrated dev preview follows.
