# Change 0002 — controlled Linux-first development

Maintainer requested the process reset on 2026-12-02 before additional editor features.

Follow the plugin repository's root build.yml and standalone buildctl pattern. Dependency-aware profiles: plan (controller tests), fast (core units and stdio stub), ui (native editor without embedded runtime), runtime (embedded interpreter tests without GUI), native (standalone worker and actual CAD CLI), full (shipping binary and real desktop), qualify (full Linux first, then native compile/geometry on Windows/macOS). Internal platform profile is used by secondary runners. No routine platform matrix. Explicit checkpoints only. Caches and one locked dependency graph; bootstrap lock must be committed after first verified run.

Separate core Rust library and Cargo features desktop/native-runtime. Actual document logic is shared between GUI and remote API. The stdio test peer exercises the real MCP client and refuses stale tokens, missing tools, wrong protocol/ID, and tool errors. It cannot prove real geometry. Builds without native-runtime explicitly refuse Native execution. Retain all original runtime and desktop acceptance cases; do not claim them passed.

Acceptance: default fast CI launches one Linux runner, does not fetch Forge or SolidCraft or compile GUI/RustPython, passes controller/core/stub tests, and produces evidence even on failure. Subsequent profiles may be selected locally or by CI. Full qualification is separate and does not imply Windows/macOS GUI acceptance.

The next core slice extracts Execution and Work from the UI; the same backend trait runs both real and test work. Test mode is not exposed as a production execution mode. Native/Plugin lifecycle, double-start, source validation, consumed document token, mode switch and backend failure are tested without egui or CAD. Standard Native MCP requests are separately tested against a deterministic process peer, in addition to the proposed Plugin contract.

Results: first fast gate 46889693793 green (5 plan + 7 core + 1 stub); second 46890570474 green (5 plan + 9 core + 2 stub). Both used one Linux runner; cross-platform jobs skipped. Committed the verified resolved Cargo.lock, removed temporary lock export, and require it in all normal profiles. Runtime and UI gates are still open; existing compiler failure in the earlier all-platform run is not waived.
