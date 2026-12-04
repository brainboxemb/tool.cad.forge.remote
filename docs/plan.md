# Development plan

Updated 2026-12-04. GitHub issues are the work queue. This is a forward roadmap; historical runs belong in [log](log.md) or individual [changes](change-index.md). Current baseline and exact blockers: [handoff](handoff.md). Architecture: [design](design.md).

| Priority | Milestone | Status / acceptance |
| --- | --- | --- |
| 1 | Repository documentation and change inventory (#165) | Documentation baseline #166 merged: current README, handoff, plan, design, manuals; history archived, all 74 changes numbered and indexed, fast green. Release contract #169 and full distribution audit/manual preview acceptance remain separate. |
| 2 | Headless application modules (#157) | Document commands #160, availability #162, parameter state #168 and headless control transport #172 merged; #115 file transaction module merged; #178 execution-job module merged after cross-platform consumer and final fast. #187 separates workbench/source presentation, actual mcp-ui passed; final fast required. Separate owner orchestration and presentation where justified; direct unit tests and actual Linux mcp-ui, preserve previous cases. |
| 3 | Local developer reproducibility and CI | Use existing fast/ui/mcp/native profiles. #173 adds command-level timing and fixes documentation checks omitted by discovery. #175 separates native and Assistant Cargo feature-cache lanes; cold and warm consumer qualification passed with measured improvement (see change document). #179 aligns with the [shared Rust standard](rust_standard.md); #180 implemented the existing Python-only plan for proven narrative-only diffs and passed fast. Actual code-change integration and narrative-only PR selection passed; narrative-only dev push passed. Standard Cargo dependency reuse; no new custom cache. Keep measuring feature/cache costs; no unverified speed claims. #182 retired historical SDK probe after actual MCP UI and final fast; #185 preserves real WASM/CAD regression harness under tests, full gate required. No fake geometry acceptance or unnecessary runner profiles. |
| 4 | Runtime library integration (#163/#164) | Blocked on separately managed Runtime #83/#95 cleanup and qualified public library. Use its qualified interface and immutable pin; no default worker removal until linked validation, native containment tradeoff and actual cross-platform acceptance. |
| 5 | Common ForgeScript execution | Depends on Runtime generic execution and capability contract; reuse Remote CAD adapter, compare real geometry and reopen, reject stale source and prove rollback. Native remains trusted-only until qualified. |
| 6 | Integrated preview | Exact Linux and Windows assistant-preview gates with same locks/identity, actual GUI and native geometry, both manuals and license files. Manual Windows/provider/window usability recorded separately. |
| 7 | Stable release | See [release contract](release.md); complete dependency distribution audit; reconcile main/dev through normal merge, explicit release approval, tagged version and checksummed portable assets with compatibility matrix. No release yet. |

## Development sequence

Choose a bounded issue, document change and acceptance, branch from dev, implement and independently test. Merge only with required evidence. Default fast excludes GUI, interpreter, CAD and frozen source downloads. Run actual mcp-ui for presentation/control changes and real native/consumer gates for CAD behavior. Reconcile stacked experimental PRs before any integration; do not treat a successful fixture as general execution support.

Update handoff in place, changelog for user-visible changes, design for durable decisions and log for historical evidence. See [developer manual](developer_manual.md) for commands.
