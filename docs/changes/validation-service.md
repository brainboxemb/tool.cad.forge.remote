# Revision-bound validation service foundation (#134)

Depends on #135 for the candidate Step0077 consumer. The validation service
is separate from Workspace source mutation, Editor placement and MCP
session authorization. This slice adds the owner-side scheduler and worker
boundary without enabling a runtime adapter or exposing a tool.

One serial worker with capacity-one request/result channels. Observe
Workspace model IDs and source revisions for both human and Assistant
changes, coalesce syntax validation after 300 ms, prioritize explicit
current-revision model/IR validation. Do not retain source snapshots for
queued revisions; copy the current source only at dispatch. Empty source
has its own status. Discard stale or closed-model results and do not block
the owner on channel operations or worker shutdown. A worker disconnect is
unavailable, never native fallback. Separate syntax validity, model/IR
validity and unavailable statuses; none authorizes CAD execution.

First qualification uses deterministic owner-side tests with manually
driven channels, not a fake claim of actual Python validation. The real
shared runtime SourceValidator, immutable guest packaging, editor UI and
session-scoped MCP model_validate will use this foundation after their
respective gates. Session authorization must remain at the MCP boundary.
Live syntax is automatic; full isolated IR evaluation is explicitly
requested initially, to avoid expensive execution on each keystroke.
No UI or runtime changes and no permission changes in this slice.
