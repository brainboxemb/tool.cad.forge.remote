# Integrated MCP server — design proposal (#11)

Status: preparation, not implemented or qualified. Native-first; review before implementation. This is a new issue, not a change to the shared runtime or existing preview PRs.

## User experience

Open Forge CAD Remote normally, open or create a model and connect SolidCraft as today. In a proposed Tools > MCP Server dialog, explicitly enable local MCP, see Off / Read only / Trusted authoring, endpoint, connected clients and granted workspace; copy a client configuration (without embedding secrets in logs) and revoke access/stop. The user retains control of Run and source files; AI edits are visible in the same source tabs. No Conda, external Python package, Git clone or managed catalog is required for ordinary local model authoring. A client such as VS Code Copilot or Codex connects to the already-running instance, not a newly spawned CAD session.

## Roles and ownership

```text
AI client
    | standard MCP (incoming server, opt-in)
Forge CAD Remote
    | MCP server adapter -> semantic command dispatcher <- GUI
    | source workspace / revision / execution lifecycle
    | shared Forge Runtime (embedded RustPython + pinned Forge)
    | outgoing SolidCraft MCP client (existing)
SolidCraft CLI / desktop
```

The current src/mcp.rs is the outgoing client; name the incoming module mcp_server to avoid confusion. Keep src/control.rs's authenticated test/control transport available. Both adapters submit validated commands to the existing UI-thread dispatcher/queue; neither directly mutates the workspace or starts an alternate worker. Extract only the transport-independent request/response boundary needed for reuse, avoiding a large refactor. The shared runtime remains the only interpreter and compiler. Preserve native staging, independent host verification, and publication/rollback checks. Plugin mode remains deferred.

## Transport decision (proposed)

Use standard Streamable HTTP on 127.0.0.1 with a dedicated /mcp endpoint and opt-in per-instance credentials; natural for a running GUI process. Do not bind a LAN address. Pin the supported MCP revision and a compatible Rust SDK only after checking real client interoperability and Rust/Cargo lock compatibility; use the official protocol reference https://modelcontextprotocol.io/specification/2025-11-25 and verify newer revisions before implementation. Negotiate supported versions, implement lifecycle/initialization and tool listing/calls for the chosen revision, and use correct protocol errors and tool-result envelopes. No custom JSON-RPC endpoint advertised as MCP. Explicitly consider a bundled same-executable stdio bridge for stdio-only clients later; it must attach to the same instance and use the same permission checks, never launch an independent interpreter. No dependency or Cargo.lock change in this proposal.

## Initial tool contract (names provisional)

| MCP tool | Existing semantic operation / gap | Permission |
|---|---|---|
| app_info | app.info + exact app/Forge/runtime/host identity | read |
| editor_tabs | editor.tabs (#5) | read |
| editor_read | editor.get_source; return stable tab ID, revision, dirty state | read |
| connection_status | connection.status | read |
| run_status | build.status; add immutable run ID, source identity, structured diagnostics | read |
| editor_new | editor.new (#5) | edit |
| editor_select | editor.select_tab (#5), explicit tab ID | edit |
| editor_write | editor.set_source; require expected tab/revision, preserve dirty edits | edit |
| workspace_open | editor.open; explicit granted folder only | edit |
| workspace_save_as | editor.save_as; no-clobber, granted folder only | edit |
| run_model | build.start; require expected tab/revision, mode and explicit trusted-run permission | trusted execution |
| model_parameters | existing real verified parameter snapshot, tied to run | read |
| forge_reference | matching embedded Forge API and qualified examples | read |
| model_inspect | later: typed actual CAD summary, bodies, bounds/volume | read |
| model_render | later: actual CAD PNG, bounded output, not editor screenshot | read |

Tool allowlist is separate from all remote-capable commands; do not expose connection.configure, arbitrary CLI or shell, unrestricted engine.execute, plugin switching, local-only file Save, or arbitrary filesystem read. Tool schemas are derived from shared command metadata where applicable; additions to the MCP contract require explicit mapping and tests. UI screenshot is not CAD render. Source editing alone is not execution. Build status must distinguish queued, running, failed, verified and outcome unknown, with no automatic mutation retry. Existing build.start has no revision input: add guarded semantic dispatch atomically before exposing MCP run. Stable tab identity and stale revision guards from #5 must be proven on integrated dev. Existing workspace grants restrict file commands, not open editor content: the MCP grant policy must explicitly authorize which open tabs may be read, edited or run, with no accidental disclosure.

## Trust boundary

- Off by default. Local authentication before tool dispatch; token generated with OS secure randomness, never a tool parameter or logged; revoke on stop. Validate Host and Origin; reject unapproved browser origins and non-loopback binds. No unauthenticated remote endpoint or public tunnel guidance.
- Read-only access is an explicit grant to selected documents/data, not permission to read all open tabs or arbitrary paths. Separate source editing and trusted execution; do not silently elevate. MCP execution of AI-provided source is blocked until the shared sandbox is qualified (brainboxemb/lib.rs.cad.forge.runtime#8). A trusted client grant is still required, but is not a substitute for source isolation. Existing native manual execution remains trusted-only and outside the MCP execution route. Read-only mode must never execute code. Do not describe workspace path guards as a Python sandbox.
- Preserve no-clobber, path traversal/symlink guards, strict schema validation, bounded requests/results and single execution lifecycle. Recheck permissions and expected tab/revision at dispatch, not just discovery. Keep credentials, raw source and sensitive paths out of operational logs by default. Stop/revoke denies queued future dispatch; do not claim cancellation of already running CAD unless actually supported.

## Legacy comparison and migration

Reference: brainboxemb/tool.cad.mcp.forge (README: FastMCP 2.14.7, Forge/SCPF 0.29.0, SolidCraft 0.50.0). Its local workflow includes workspace list/read/write, compile/replay, analyze/evaluate/components/snapshot and modeling/solidcraft-control/solidcraft-to-forge skills. Port the authoring workflow, version-matched documentation and verification semantics to the desktop as needed, not old Python code or API signatures. Remote uses its own pinned new Forge and SolidCraft 0.53.0. Existing managed catalog workspaces, catalog owner scoping and conversion of arbitrary existing .sc models remain later parity items, not desktop MVP blockers. Keep the legacy repository intact pending an explicit migration decision.

## Sandbox prerequisite (maintainer request)

Qualify capability-isolated Python in the shared runtime before enabling MCP compile/run. Prefer the same RustPython/Forge frozen inventory compiled to WASM, with a restricted host engine and no ambient WASI filesystem, network, subprocess or environment capabilities. Keep CAD transport, credentials, staging and publication outside the guest; use strict typed and budgeted host calls. No fallback to unrestricted native. See [runtime issue #8](https://github.com/brainboxemb/lib.rs.cad.forge.runtime/issues/8). This does not block read-only MCP protocol preparation. Existing manual trusted Native preview remains unchanged until a qualified replacement is available. The final MCP acceptance must include sandbox negative tests and independent geometry parity.

## Qualification slices

A. Fast: pure protocol/tool mapping tests with deterministic dispatcher fake, unknown tool and malformed schema, handshake/version, denial before dispatch, stale revision, read-only versus trusted execution; no GUI/RustPython/CAD downloads.
B. UI: actual open editor and standard independent MCP client; enable/disable, source reads/edits, tab changes, user edits during AI requests, permission revoke, no hidden duplicate editor, existing clipboard and diagnostics regression. Include auth/Origin/Host and client configuration tests.
C. Native: real SolidCraft using the existing pipeline. Client creates a 60 x 20 x 4 mm plate with centered through hole diameter 8 mm using version-correct Forge syntax. Expected volume 4800 - 64*pi = 4598.938070 mm^3 (tolerance documented in test); one closed solid; confirm bounds and through hole independently. Syntax/geometry failure keeps prior CAD document unchanged. Parameter and inspection results correspond to exact run. Real render if offered, not a placeholder.
D. Full Linux first, then Windows preview of the same lock/pin. Validate actual packaging; client works without system Python/Conda, no spurious console. Manual Windows/AI-client acceptance recorded separately. No installer required.

Use root ci.yml/build.yml and existing profiles, smallest gate for each slice. Keep existing PR #8/#9/#10 heads and active CI unchanged. Implement on fresh integrated dev after their qualification; carry this issue's design forward and update manuals/changelog when behavior exists. No release or legacy retirement in design phase.

## First implementation slice: read-only semantic gateway

The active Remote baseline is qualified parameter editing (#28, f35a8ab7). Begin with a pure Rust module, no endpoint or SDK: four tools app_info, connection_status, editor_tabs, editor_read. Only explicit metadata grants and the exact active tab/revision are readable. The Workspace can replace an empty tab without changing its ID, so a tab ID alone is not authorization; a source edit or selection change invalidates the grant. Grant generation is checked at dispatch and revocation invalidates queued reads. The dispatcher must run synchronously on the UI thread with the actual current binding. Never return raw UI state, connection endpoints, document IDs, process identity, all open tab names, or unreviewed fields. Run status and parameters need a separately verified run/source/design binding; defer them rather than leak unrelated results. No source mutation, Python evaluation, transport, or public server in this slice. This is not MCP interoperability qualification. The existing control API is unchanged.
