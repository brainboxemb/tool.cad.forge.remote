# Change 0189 — Immutable source and release inventory

Refs #189/#179/#169 and Runtime #95. Same Python-only release-inventory profile and source identity convention as Runtime. Read immutable Git commit objects, resolve standalone or inherited package metadata, verify package identities in committed locks, record hashes for actual release/build inputs, product lock identities and separate qualification-only lock. Record exact Runtime repository/revision and SolidCraft target/assets; do not infer actual frozen source licensing from moving upstream dev. No product dependency, pin, version, package, release or workflow change.

Acceptance: deterministic actual Git inventory, dirty working inputs cannot alter a selected commit, invalid version/identity/pin rejected, separate test lock identified, profile remains Python-only with aggregate ci and no artifact authorization. Qualify actual release-inventory then restore fast; reconcile with workspace #188. Actual resolved dependency/license metadata is a subsequent milestone.

## Qualification

Exact head `717bd4cfb57eee619bf0950e0c1a6e8e695a0e67`, [47328341083](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47328341083): Python-only release-inventory passed; 62 controller tests, 561 product lock identities and 122 separate test lock identities. No Rust or CAD. Verify job 18s. Restore fast; no release authorization.
