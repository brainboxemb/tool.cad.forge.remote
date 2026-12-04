# Change 0188 — Shared Rust workspace infrastructure

Issue #179, follow-up to 0179; related Runtime #95/#99/#100. Maintainer reconfirmed common infrastructure on 2026-12-04. The shared CI workflow, independent Build workflow and composite action are already byte-identical to Runtime #99. Adopt the same standard Cargo workspace conventions, not a second custom library build system.

Scope: explicit resolver 3 root workspace; common package/version/dependency declarations; retain exact dependency constraints, member optionality, existing Cargo.lock, toolchain, product features and immutable Runtime pin. Support version inheritance in build identity and package manifest readers, including the old standalone Runtime format. No new crates merely for organization. Exclude the current pinned .deps checkout and the test-only tests/wasm-cad compatibility crate until the public shared library is qualified; do not combine separate locks without Cargo resolution and identity review.

Acceptance: root product Cargo.lock and test-only lock byte-identical, standard locked Cargo on Linux and Windows; all existing actual assistant-preview, validation and native CAD gates; separate actual wasm-cad gate preserving all thirteen regressions, fast tests and metadata/version checks. Record compilation and wall timing, no unqualified performance claim. Restore fast before merge.

Next infrastructure milestones: source/release inventory (no publish), standard dependency cache alignment with Runtime's qualified shared action, then Git rev/tag consumption and separately trusted guest, consolidate the remaining test-only lock once compatible. No version bump, release, dependency upgrade, Runtime repin or new process authorized.

## First candidate failure and correction

Linux [47327470986](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47327470986/job/145022310768) stopped during the pinned validation guest build: Cargo discovered the new outer workspace because excluding `.deps/forge-runtime` alone does not exclude every nested legacy package. The exact pinned tree contains three independent manifests under experiments (bootstrap, guest, host). Exclude each explicitly in the consumer workspace without modifying downloaded Runtime files or any lock. Preserve the full qualification; no new Runtime pin or accepted result inferred from the failed run.

## Second failure and standard Cargo correction

[47328042125](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47328042125) failed on both platforms even after all nested legacy manifests were explicitly excluded. Cargo's known [workspace member/exclude overlap issue #6745](https://github.com/rust-lang/cargo/issues/6745) matches this topology: an explicit root member `.` overrides nested exclusions. Root package membership is implicit by Cargo convention (also in the new Runtime workspace). Remove the redundant explicit member; retain exact legacy package exclusions and default root selection. Reconcile accepted #190/#194 source-inventory and shared CI policy, adapt the source inventory to the implicit root. This is a hypothesis pending real locked Linux/Windows builds and the separate WASM/CAD harness; no modification to immutable Runtime checkout or locks.

## Qualified candidate and final reconciliation

Exact workspace candidate `cfca0f04`: [assistant-preview 47330966261](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47330966261) passed Linux and Windows. Separate [wasm-cad 47332869026](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47332869026) on qualification branch #200 passed 12 actual shared/dynamic cases and the expected symbolic-source denial observation, without enabling symbolic support. Restore fast and reconcile with #192 dependency inventory on dev; final fast and subsequent integrated qualification remain required. No runtime or lock changes.
