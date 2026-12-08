# Forge CAD Remote — software design

Status: current architecture and approved direction, not a claim that the target is shipped. See [handoff](handoff.md) for exact dependency identities and [plan](plan.md) for remaining gates. Detailed rationale: [modular application proposal](changes/0157-modular-runtime-integration.md), Remote #157/#158 and [Runtime architecture](https://github.com/brainboxemb/lib.rs.cad.forge.runtime/issues/73).

## Scope

Forge Remote is a document application for editing ForgeScript, with optional Assistant and SolidCraft integration. It is not a CAD geometry engine or a second Forge modeling API. Human and Assistant edit the same model representation. Forge DEV owns modeling semantics and backend translation; the shared Runtime owns Python evaluation and sandbox machinery, with generic CAD transport and trusted read-only MCP inspection as the target; the consumer owns user permissions, transaction authorization and publication decisions. Current CAD adapters remain transitional.

## Execution architecture and trust boundaries

![Forge CAD Remote — target execution architecture](architecture/runtime-sandbox.svg)

[Open the editable SVG](architecture/runtime-sandbox.svg). This is the requested target, not shipped behavior; the red note identifies deviations still present on DEV. ACP and incoming scoped MCP are Assistant-facing; outgoing MCP is the separate CAD transport. The WASM sandbox contains the authored source, RustPython, CBPF and the in-memory import interface. The host preprocessor collects only authorized source files (including editor overlays) as a typed immutable ProjectSource manifest before entry. The guest imports logical modules from memory, not the host filesystem. This is a source loader, not a general read/write virtual filesystem. Validation uses the same source interface but never receives a CAD handler. The trusted Wasmtime host is outside the sandbox. Maintainer decision 2026-12-08: the shared Runtime owns the reusable SolidCraft MCP inspection interface and generic model command transport. CBPF alone constructs modeling commands and interprets CAD semantics; the host forwards the opaque requests only within an independently authorized private CAD session. Runtime's inspection API is a separate trusted, read-only host capability (backend identity, document/revision, parameters, measurements, model inventory). Neither inspection nor transport grants guest authority. Remote owns user authorization, source and run identity, publication decisions and presentation, not CAD modeling schemas or inspection reply parsing. See [Runtime #186](https://github.com/brainboxemb/lib.rs.cad.forge.runtime/issues/186). The existing consumer adapter is transitional until that API is qualified.

The dashed host artifact route is a target interface for binary exports and scoped references, not a claim that general in-memory CAD export is already qualified. It is separate from project source imports and grants no ambient file access to the guest. The generic permission contract, export route and legacy retirement remain to be implemented and qualified. The existing limited CAD grant remains enforced until a replacement is proven.

## Current implementation

```text
Main document window (egui)
  ├─ tabs / editor / Problems / Output / Parameters
  ├─ docked Assistant or separate native OS viewport
  ├─ local semantic command dispatcher
  └─ application owner
     ├─ Workspace + ForgeModel + revision/dirty state
     ├─ Execution / retained ForgeRun results
     ├─ ValidationService / revision-bound diagnostics
     ├─ Assistant session + model grant
     └─ injected integration boundaries
        ├─ optional ACP child / local incoming HTTP MCP
        ├─ optional local JSON-RPC control
        ├─ linked validation service (shared ABI 4 guest, no CAD handler)
        ├─ experimental WASM Run → same compiled Runtime → private SolidCraft CLI
        └─ trusted native Run child (temporary) → private SolidCraft CLI
             both → verification → owner-controlled separate-tab publication
```

| Module(s) | Responsibility |
| --- | --- |
| `workspace.rs`, `forge_model.rs`, `document.rs` | Sole owner of source identity, revisions, dirty state and tab selection. |
| `commands.rs`, `document_commands.rs`, `document_io.rs` | Shared semantic command contract, pure availability, in-memory edits and guarded file operations. |
| `file_worker.rs`, `file_ui.rs` | Internal asynchronous file transaction and thin owner/UI adapter; compare complete original Workspace before committing. |
| `execution_job.rs`, `execution_ui.rs` | Internal bounded asynchronous CAD work and live/final trace; injected backend and wake, no GUI in job. |
| `execution.rs`, `forge_run.rs`, `parameters.rs`, `parameter_state.rs` | Asynchronous run coordination, immutable run history, accepted parameter observations and revision-bound drafts. |
| `run_history.rs`, `run_history_ui.rs` | Borrowed active-model run projection and read-only document Runs panel, including aggregate comparison with the preceding retained run; only the selected run ID is UI state. No inferred geometry equivalence or body correspondence. |
| `validation.rs`, `validation_worker.rs` | Debounced syntax and explicit semantic checks; linked validator and strict diagnostic contract, legacy process adapter for comparison only. |
| `assistant.rs` and children | ACP conversation, discovery, process lifecycle, session-scoped model authorization. |
| `model_access.rs`, `mcp_bridge.rs`, `mcp_server.rs`, `incoming_mcp.rs` | Owner-dispatched MCP model tools, scoped access and revocation. |
| `forge_reference.rs` | Exact upstream Forge DEV modeling contract and provenance; not a new registry. |
| `control_transport.rs`, `control.rs` | Headless bounded local JSON-RPC transport and thin GUI wake adapter. |
| `mcp.rs`, `native.rs`, `process_transport/` | Outgoing SolidCraft commands, native interpreter worker, staging and bounded transport. |
| `cad_publication.rs` | Shared host-owned exact desktop binding, staged file publication, immutable snapshots and verified observations; no interpreter dependency. Callers are trusted native and the owner-authorized experimental WASM route. |
| `main.rs`, `source_ui.rs`, `workbench_ui.rs`, other `*_ui.rs`, `theme.rs` | Composition/shared dispatch, source editor and frame/owner-loop presentation, respectively. Refactor large mixed responsibilities without creating additional model state. |

## Model and window ownership

The root document window owns Workspace. The Assistant is docked beside the editor by default; undocking moves the same session into a native OS viewport. Closing it revokes that session, not the document. Selection does not widen an Assistant grant. The model ID and revision identify source, not a native SolidCraft tab. Unsaved source and dirty confirmation are authoritative in Workspace. Local Run can prompt about dirty parameter drafts; direct/remote build cannot bypass confirmation. Retained run measurements refer to the exact verified run, not the currently active CAD document.

## Protocols

- ACP: Assistant client protocol for agent connection, messages, tool activities and cancellation; an installed agent retains its own OS permissions.
- Incoming MCP: separately authenticated local access to permitted model and run data; revocable session grants; model edits remain in memory. An authorized model edit or validation is not authorization to execute or publish CAD.
- Outgoing MCP: target shared Runtime transport and read-only inspection API to a selected SolidCraft desktop or private geometry session; current adapter still lives in Remote. Enforce exact host identity, bounded deadlines, no automatic retry, original-document preservation and independent verification.
- Local JSON-RPC: optional owner-controlled test/control interface; shares the semantic commands, schema and enablement. Disabled unless explicitly configured.

## Validation versus execution

Syntax check compiles without executing authored code. Explicit model validation evaluates Forge model definitions and IR in the bounded shared ABI 4 WASM guest without a CAD handler; no native CAD calls, no publication. Results are tied to the exact source revision; stale results cannot update the new revision. Unavailable is distinct from invalid and valid.

Current Native Run executes only trusted local source via the shared embedded runtime. It is NOT a Python sandbox. AI-origin Run remains denied in Native. The experimental single-source WASM route can accept a deliberate local Run of an Assistant-authored snapshot; the owner checks the exact source, revision, provenance and deadline again before publication. No project admission change or automatic Assistant execution. The qualified Linux and Windows experimental editor build uses the same Run owner and Job channel with the public shared Runtime execution facade and consumer-owned Box/Sphere grant, including the reviewed Simple Box parameter declaration and referenced-dimension subset. Connect prepares the compiled trusted guest off the GUI thread, and the same worker stages then publishes only after owner authorization. The X11 fixture must qualify the local Run, denial and recovery. The existing Communication ring receives metadata-only events; Runs retains whitelisted runtime metrics and bounded guest output. No extra worker or CAD implementation. The Windows WASM preview is qualified for the same limited scope; general WASM modeling, WASM parameter editing and AI-origin Run are not qualified as production routes. Plugin mode is deferred; no silent fallback to native for untrusted source. A valid model/IR is not proof of valid geometry.

## Target dependency direction

```text
Presentation and composition root
    → application services / Workspace / command policies
       → runtime port → qualified shared Forge Runtime / Wasmtime
       → CAD port     → SolidCraft MCP / private transaction / publication
       → Assistant port → ACP and scoped MCP
```

Use ordinary Rust modules; keep core independent of GUI, interpreter, actual provider and CAD wherever possible. One service per responsibility, injected ports for tests. Keep file operations at explicit boundaries. Compile expensive WASM work off the UI owner thread. Reuse shared library rather than reimplement Forge. Prefer one user-facing executable; statically linked library is sufficient for modularity. A separate process requires a concrete containment rationale because WASM does not isolate native host crashes. The maintainer reaffirmed one executable under #157: qualify linked validation in the existing portable profiles without a sibling worker. The unified guest uses fresh bounded stores and validation receives no CAD handler; a fatal native engine abort is no longer independently contained. #282 integrated one ABI 4 module and shared compiled Runtime on DEV. Historical guest variants are no longer built by Remote qualification (#290); the pinned Runtime retains its historical regression evidence. Retire the trusted native route after equivalent CAD acceptance.

The experimental general execution transport calls the existing Forge EmbeddedConnector with a native command name and structured arguments via a bounded WASM interface. Runtime owns the safe interpreter/ABI, Remote owns scoped CAD capabilities, deadlines and private transaction; SolidCraft owns actual geometry. Generic transport is not unrestricted MCP passthrough. Geometry-specific expected values belong in tests, not the application core. The existing reviewed command grants, schema checks and modeling-specific reply rules are transitional, not a future extension point. The target uses an independently trusted backend capability boundary; moving the existing modeling policy verbatim to Runtime or trusting a manifest supplied by guest Python does not meet that boundary. The current CLI process is launched with --all-tools and a scoped workspace; that alone does not demonstrate containment of every command, external side effect or cross-document action. Do not remove the current restriction or add unrestricted forwarding until denial, cleanup and native isolation are independently proven. No production authorization until actual model/geometry/reopen and rollback gates pass. Same runtime semantics for both human and Assistant; the SolidCraft plugin uses a WIT adapter in its own repository.

## Verification boundaries

| Boundary | Independent test |
| --- | --- |
| Model, workspace, commands | Headless state/revision/dirty/permission tests. |
| Validation scheduler | Injected validator, debounce, stale results and errors; actual guest separately. |
| Execution orchestration | Injected backend, run states, stale refusal and history. |
| Assistant / ACP / MCP | Scripted protocol peers, scoped access, cancellation and revocation; actual provider acceptance separately. |
| Presentation | Real GUI with deterministic peers; layout/window/control tests. |
| CAD adapter | Bounded transport tests and real isolated SolidCraft CLI, independent measurements and reopen. |
| Integrated package | Exact binary and dependency identities, Linux GUI/native and Windows native/Assistant process tests; manual Windows GUI/provider acceptance separate. |

Use existing [build profiles](developer_manual.md) and do not multiply them merely to label modules. Never replace real CAD acceptance with a stub or cached proof.

## Repository architecture

Follow the [shared Rust standard and Remote-specific transition](rust_standard.md). Keep the application composition root thin, use the standard Cargo dependency graph and retain real integration tests. Historical synthetic probes belong in Git history; still-relevant real qualification harnesses belong in regression tests. No new standalone cache or runtime implementation.

## Durable decisions

- Main stable, dev active; independent accepted milestones merge into dev. No release without qualified exact artifacts and explicit approval.
- Pin Forge, Runtime, Rust and SolidCraft; immutable source and lock identity must agree. Update modeling reference together with the runtime.
- No new execution grants, consumer pin change, or removal of worker is implied by this design.

## Local project descriptor (candidate, #268)

`explorer.rs` / `explorer_ui.rs` own a bounded asynchronous directory inventory and local presentation only. `project.rs` / `project_ui.rs` own the optional versioned descriptor, association, explicit edit/save and project UI. These do not mutate the remote workspace grant or duplicate CBPF import resolution. Python entry files are opened through the existing guarded file transaction. A project with import paths must not run through the source-only Runtime; the shared Runtime multi-file request design is tracked in Runtime #125. See [Change 0268](changes/0268-project-explorer.md).
