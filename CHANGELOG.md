# Changelog

All notable changes to Forge CAD Remote are recorded here. Entries under Unreleased describe changes on the development branch, not a released product. No versioned release has been published.

## [Unreleased]

### Added
- Experimental WASM Run builds directly into a new SolidCraft desktop document through MCP, without staging a temporary CAD file; failed Runs retain partial generated geometry if any (#309; qualification pending).
- Read-only parameter refresh from the bound SolidCraft document also works in WASM preview mode, without Python execution or editing rights (#123).
- CBPF Step0117 and SolidCraft 0.57.0 qualified integrated preview: exact 160-operation modeling reference, consumer-owned reviewed backend schemas and generic WASM qualification; no new permissions, native fallback or published release (#276).
- Integrated portable preview candidate: combine the existing native/Assistant desktop and paired project validator with the same opt-in WASM Run for Linux and Windows; require actual editor/publication evidence for the exact packaged binary. No expanded CAD grant or native fallback (#247).
- Optional local folder Explorer and `cbpf/proj.yml` project settings: browse a directory tree, open Python tabs or an explicit project entry, create an adjacent descriptor, edit ordered relative import patterns in a single Project Settings form, and save with external-change protection. No remote permission grant or automatic execution; local project validation uses the isolated Runtime; actual project Run is qualified for the limited Linux WASM development build only (#268).
- CBPF Step0110 candidate: exact 157-operation reference and canonical cbpf source imports; unchanged native/Assistant scope (#266).
- Step0103 preview candidate: exact upstream modeling reference with 137 operations, including assembly, configured components, native plastic features and tapered extrusion. Preserve existing native/Assistant permissions (#210).
- Experimental local WASM Run admits the qualified Simple Box parameter subset, retaining read-only parameters in the Parameters and Runs panels (#242).
- Experimental WASM Run uses the public shared Runtime facade with live command metadata, bounded execution metrics and buffered source output retained in Runs; literal Box/Sphere scope and permissions unchanged (#237).
- Problems diagnostics with valid source lines can navigate to and select the line in the exact editor revision (#224).
- Explicit Linux-only experimental WASM Run build: shared guest, existing asynchronous Run and owner-authorized separate-tab publication for the named Box/Sphere subset, with retained history and live Communication. No default, parameter-edit or Assistant permission change (#231).
- Forge DEV Step0085 root snapshot and exact generated authoring API: hole composition/transforms, Loft, sketch revolve and AxisLine; preserve original build provenance (#210).
- Help > Forge API reference: browse the installed version-bound modeling contract, search operations and geometry types, and copy signatures without editing or executing source (#219).
- Runs panel compares body counts and measured closed-body volume sums against the preceding retained source run, without inspecting the live CAD document (#214).
- Document Runs panel: inspect retained source revisions, run status, logs and verified historical body/parameter snapshots without querying the active CAD document (#208).
- Portable preview includes standard SHA256SUMS for all packaged files, verified against the qualified binaries and complete package inventory (#196).
- Upgrade the shared runtime and its exact generated modeling contract together to Forge DEV Step0077; all 105 public modeling operations discoverable (#134).
- Assistant authoring: version-bound Forge DEV API index and lookup from the existing qualified modeling contract (#132).

- Document-first workbench: Assistant opens beside the editor by default, with document diagnostics in the left column. Undock/Dock moves the same Assistant session to/from a real OS window; no overlapping internal document or Assistant windows (#128).
- Shared isolated validation worker, revision-bound model validation and Problems pane for human and Assistant source edits (#134).

- Experimental explicit Assistant model-authoring grant using the shared in-memory ForgeScript model and retained source-run results; no agent execution or disk persistence (#119).
- Retain verified parameters and body measurements for the exact source run, accessible through scoped MCP tools (#119).
- Connect the Assistant without requiring a working directory; an explicit override remains optional (#119).

- Assistant agent picker with GitHub Copilot CLI, missing-agent hints and temporary Add agent profiles (#91).
- Structured live Communication timeline with logical MCP link and request IDs (#89).
- Native Named/Dimensions parameter metadata table with counts, key markers and filter; staged numeric editing unchanged (#85).
- External MCP server setup templates for Codex and Claude Code, separate from optional Assistant (#87).
- Give Forge Remote independent graphite and daylight workbench palettes with teal accents and stronger semantic contrast (#82).
- Declare the MIT project license and retain upstream source notices in future portable packages (#80).
- Optional Assistant setup preview with local ACP adapter discovery (no agent launch or chat yet) (#76).
- Optional MCP Agent window with exact source grant identity and bounded local owner activity (#68).
- Named top-level Python region checkboxes with source-visible persistent disable state, exact reversible restoration and undo/redo (#55).
- Local Comment and Uncomment editor buttons, preserving selected lines, indentation and undo/redo (#55 first milestone).
- Optional incoming MCP one-shot source proposal review in the desktop: explicit local Apply/Reject, revocation, and session-local AI-origin Run guard (#43). No remote execution or preview release.
- Experimental non-default `incoming-mcp` feature: local read-only metadata or explicitly granted active Python revision, with revocable credentials and no edit/run tools (#37).
- Edit numeric user parameters in Remote and Apply to a newly validated CAD tab; retain the Python source and original CAD design (#26).
- Report the actual connected SolidCraft desktop version and commit in About and connection status, independently of the immutable target version (#23).
- Help > About, copyable immutable development build identity, --version-json and portable manifest provenance (#19).
- Independent source tabs, multi-select Open, New/Save/Save As and keyboard shortcuts; version/revision in the title bar and version in manifest (#5).
- External-to-editor system clipboard regression test (#5).
- Communication panel with bounded MCP method, direction, result and timing metadata, including isolated native staging, and Copy communication.
- Read-only user parameter snapshot from the generated SolidCraft design (name, expression, value, unit).
- Copy output action and selectable output text.
- Local Browse action for the SolidCraft CLI executable.
- Include CHANGELOG.md alongside both manuals in the portable preview.

### Changed
- Allow a deliberately requested local experimental WASM Run for a single Assistant-authored source, retaining provenance and native/remote restrictions (#311).
- Adopt the supplied matching teal dark and light workbench palettes, green connection status and teal primary Connect/Run actions; preserve existing control spacing (#307).
- Place Assistant Connect after agent selection, explain actual source-edit blockers and make pending parameter review accessible from status (#310).
- Integrated preview uses one shared compiled Runtime and one embedded ABI 4 WASM guest for offline validation and experimental CAD Run; verified reuse and smaller portable packages. No separate validation executable, expanded CAD grant or native retirement (#280).
- Use the existing linked validation library in new portable Assistant and integrated previews, with a single executable and zero-import validation guest. No separate validation worker, no CAD permission or default Run expansion (#157; Linux/Windows qualified).
- Separate current documentation, historical evidence and application design; clarify independent developer test profiles and current preview limitations (#165).
- Conversation-first Assistant dialog with readable user bubbles, selectable replies, elapsed time, activity groups, compact settings and bottom composer (#128).
- Assistant Connect automatically establishes scoped ForgeScript model access and supplies grant-aware CAD context; read-only and chat-only are advanced alternatives (#127).
- Qualify frozen Forge DEV Step0063 standard Enum inputs and three native geometry variants (#62).
- Refresh parent operation communication during execution, rather than only on completion (#66 first slice).
- Qualified Forge DEV Step0062 with SolidCraft 0.54.1 and Bolted Flange composite TOP, independent geometry and eight sequential plus batch parameter changes (#51). Development checkpoint only.
- Qualified Forge DEV Step0061 with SolidCraft 0.54.1, direct Plate/Vent feature patterns and independent native parameter-edit regressions on Linux and Windows (#47). Development checkpoint only; no new preview package.
- Development SolidCraft host target 0.54.1 and version-isolated host extraction; Linux native worker qualified against unchanged Step0056 runtime (#45). Combined Windows/desktop preview qualification pending.
- Upgrade embedded Forge DEV to Step0056, including Hole API, nullable embedded feature diagnostics and named-edge Bracket and Plate examples (#25).
- Upgrade embedded Forge DEV from Step0040 to Step0050; include straight and curved slot examples and native acceptance (#19).
- Align light and dark Remote colors with the SolidCraft 0.53 palette, including editor, menus, controls, diagnostics and readable Run/status colors (#14).
- Remove duplicate application heading, add functional menus, consistent light/dark styling and primary Run action, connection/version status strip and bounded expandable diagnostics dock (#6).
- Rename visible Build action to Run; retain existing control API IDs.
- Display connection state and Reconnect; retain a verified native connection across successful runs and opening another Python model.

### Fixed
- Preserve the exact active-document binding and application identity during consecutive CAD publications with SolidCraft 0.57.0: trusted metadata observation and stage-confined new-tab publication, without widening CAD or WASM access (#276).
- Move local and granted remote file IO off the UI owner thread; retain stale and AI-origin guards (#114).
- Reject parameter observations from failed or unexpected CAD operation replies; clear stale draft state (#167).
- Coalesce streaming ACP tool updates by tool ID, preserving title and status across sparse updates instead of exhausting the transcript event budget (#125).
- Native window close and File > Exit now offer explicit save/discard/cancel for modified tabs; active CAD operations are not abandoned (#21).
- Launch the Windows desktop without a command prompt; suppress console windows for CLI/worker children (#7).
- Default SolidCraft control port is 27878.
- Enable eframe's real OS clipboard backend (previously simulated in-app only), so copying to and pasting from other applications can work.
- Show the actual endpoint and configured executable on relevant connection failures; capture bounded, redacted CLI stderr instead of discarding it.
- Clear stale parameter snapshots when the source or connection configuration changes.

## Initial portable preview — 2026-12-02

Experimental preview, not a tagged release.

### Added
- Native Rust desktop editor with local Python source open/edit/save, explicit execution and light/dark theme.
- Embedded shared Forge runtime, SolidCraft staging and separate-tab publication with document revision guards.
- Opt-in authenticated local control API, structured diagnostics, portable Linux and Windows packages, six sample models and separate user/developer manuals.

### Fixed
- Use complete MCP tool discovery with SolidCraft 0.53.
- Normalize private Windows staging paths without relaxing SolidCraft file authorization.

Automated Linux full and Windows native qualification: run 46925581185; Windows GUI acceptance remains manual.
