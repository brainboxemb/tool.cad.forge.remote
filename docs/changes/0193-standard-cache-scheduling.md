# Change 0193 — Shared standard cache and CI scheduling

Refs #193/#179/#175; Runtime #104 Change0056. Adopt the exact common workflow/action from Runtime candidate `7d84b1081679b8eda6e0ff0d7d3c786de29fe1d7`, whose fast gate 47328883067 passed. Runtime observed an incomplete exact cache saved on cancellation; do not save failed/canceled Rust builds or workspace crates/Cargo-installed binaries. Use ordinary rust-cache settings only, retain existing compatible keys, feature lanes, verified sources/guest input caches and every existing test gate.

Separate workflow concurrency for pull requests (same PR supersedes stale work) from push jobs. After planning, narrative and build verification on dev have separate groups, and secondary platform jobs have per-platform groups. A documentation-only push must not cancel an in-flight heavy integration. Required aggregate ci remains; narrative success is not new binary evidence.

Acceptance: identical shared YAML blobs, direct structure assertions, actual fast, coordinate #104 acceptance and exercise actual code-change integration plus a narrative push while the integration is in flight. Inspect cache restore/save time and actual compiler work; no speed guarantee or deleted tests. No Runtime pin, dependencies, lock, product or release change.

## Implementation checkpoint

Exact shared YAML parity against Runtime #104 candidate, both fast gates passed. Remote #194 merged at `206adc60` after [47329814124](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47329814124). Integrated dev [47330168468](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47330168468) started; this follow-up narrative-only change is intentionally separate and does not qualify a new binary. Record actual overlap and outcomes before closing #193.
