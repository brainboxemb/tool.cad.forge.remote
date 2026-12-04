# Focused development and no duplicate review-state builds

2026-12-03: parallel workflow is merged and tested. Remote #138 run 47208258372 passed; changing the qualified draft to ready started duplicate 47209301413.
Remove only ready_for_review from PR event types. Draft PRs already run
on open and synchronize; reopen still runs CI. Ready alone does not
change any source or remove a required check. If a failed job is flaky,
rerun only the failed job(s) on the same head; new content triggers CI.
Keep the aggregate ci gate and the automatic extended dev/main policy.

Restore small fast build.yml after integration so new development
branches do not accidentally inherit a full release qualification.
Select the smallest relevant profile deliberately:
- fast: pure Rust/core, validation scheduler, data contracts
- ui: standalone editor/UI changes
- mcp-ui: Assistant/MCP changes with Linux GUI
- mcp-cross: Assistant/MCP process or cross-platform changes
- native/consumer: actual CAD geometry or runtime-pin changes
- assistant-preview: combined portable preview acceptance
The selected PR profile is not a full release qualification. Dev push and
main PR always use the configured extended profile. All inventories,
resource limits and packaging gates remain unchanged.
