# Change 0191 — Resolved dependency license inventory

Refs #191/#179/#169 and Runtime #95. Match Runtime's dependency-licenses profile, report schema and graph/notice helpers (reference Runtime 85d79123). Collect locked actual Cargo metadata for the native and Assistant desktop graph and the old separately locked validation host/guest. Bind Remote and Runtime manifests/locks to exact committed bytes before/after; use the existing pinned checkout path. Record each feature/target, package identity, declared license and bounded notice hashes; report missing metadata, no legal or publication approval. No compile, source freezing, CAD or test-only distribution claims.

Acceptance: independent unit tests for graph scope, exact lock and bounded notice paths; actual metadata on Linux and Windows, unchanged product/worker locks and Runtime pin, no heavy build, restore fast. Keep separate standard Cargo metadata cache lane, no new custom cache. Replace the old worker graphs with the qualified shared library/guest identity during migration; do not treat these historical graphs as current after repin.

## First candidate and correction

Linux 47329546745 passed actual Cargo metadata. Windows failed before metadata: exact working Cargo.toml hash differs from the committed LF blob. Runtime already has `* text=auto eol=lf`, while Remote had only the frozen modeling.json exception. Apply the same standard LF rule, retain the byte-exact modeling exception and the strict hash check. Do not normalize the measured inputs in the inventory code or loosen its identity gate. Repeat actual Linux/Windows metadata; no acceptance claim from the failed Windows job.

## Qualification

Exact head `4cd5501843576ecc825c119f40c4551694d93c8d`: [47329972177](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47329972177) actual Linux and Windows metadata passed, 66 controller tests each, verify 37 s / qualify 111 s. No application or worker compilation, no CAD. Resolved inventory sizes: native 395/370, Assistant 438/415, validation host 111/110, validation guest 227/227; each reports one package lacking declared licensing metadata, pending review. Counts are graph sizes, not distinct linked binaries or license approval. Reconcile #194 shared CI change and restore fast; LF rule verified on both platforms. No lock or pin change.
