# Change 0001 — native editor and restricted client

Status: maintainer requested implementation 2026-12-02. Development preview, not production release.

- Native Rust, egui/eframe with wgpu; own visual style and icons. No SolidCraft or ArtCraft artwork.
- Explicit loopback desktop connection via installed matching CLI; no silent headless fallback.
- Local UTF-8 Python editor, Open, Save As, dirty indicator, explicit Build and output.
- UI worker runs MCP out of the paint loop; no generic command dispatcher.
- Contract proposal: `forge-preview.status` (read, {}) returns object with `document_id`, `revision` strings; `forge-preview.build-source` (edit) accepts `source`, `document_id`, `revision`. Host/plugin must verify both tokens in the same transaction, refuse existing geometry, persist successful source, and roll back failures. MCP structuredContent or a single JSON text payload carries results; error replies are surfaced without guessing. No auto retry.
- Build disabled when no valid status; refresh connection after every attempted build. Never implicitly execute a source on opening a file or document.
- Source limit 64 KiB UTF-8. CI: format, clippy, unit tests and native compile on Linux, Windows, macOS. Manual end-to-end desktop verification remains required. Do not mark the editor integrated until the matching plugin exists and the real desktop chain is qualified.

The proposed contract is not yet a published API. Local edits are not saved to the CAD document until the plugin handles a successful explicit Build.

## Inbound remote-control interface (CI acceptance requirement)

The native editor must also be controllable from a separate test process, in addition to its outbound Forge MCP client. Use an opt-in local control server, modeled on SolidCraft's control protocol: newline-delimited JSON-RPC 2.0 on loopback only, with an ephemeral port and per-instance authentication token communicated privately to the launching test process. Disabled by default; no arbitrary process launch, shell, Python evaluation or generic CAD command forwarding. Bound request size and duration; redact credentials. A request to change editor state must be queued onto the actual app/UI controller; button actions and remote actions share the same validation, dirty-state checks and build path. File actions may only use an explicitly approved test workspace; no silent overwrite/discard. No auto-run and no headless fallback.

Proposed stable methods (names are not implemented yet):

| Method | Contract |
| --- | --- |
| `app.info` | Protocol version, app version and instance identity |
| `editor.get_source` | Exact UTF-8 editor buffer and dirty state |
| `editor.set_source` | Replace buffer explicitly, with revision/dirty guards |
| `editor.open` / `editor.save_as` | Explicit path within approved workspace; same document controller as GUI |
| `connection.connect` | Connect configured CLI to explicitly selected SolidCraft desktop session |
| `connection.status` | Connection state, document identity and revision |
| `build.start` | Same action as Build; return job identity, no duplicate execution |
| `build.status` | Poll that job: running, success, failure, or unknown outcome; structured diagnostics |
| `ui.state` | Semantic handles, enabled state, panel/widget bounds after a real rendered frame |
| `ui.action` | Activate a named real UI control, not a bypass of its enabled state |
| `ui.screenshot` | Capture actual native frame, never a synthetic screenshot |

Acceptance layers: (1) controller/transport tests with fake MCP peer and stale tokens, malformed requests, cancellation/timeout and denied operations; (2) native UI scenario tests with a real editor window and assertions on state and screenshots, including actual input/keyboard interactions for editor behavior; (3) end-to-end live desktop CI: launch isolated SolidCraft 0.53 and Forge CAD Remote, install the exact candidate plugin, set source in Remote, invoke its Build, independently inspect native geometry in the target SolidCraft session, verify document/source persistence and rollback, and save both real UI screenshots plus machine-readable evidence. Test Windows, Linux and macOS where GUI runners support it; if a platform has no available display, explicitly report the UI gate as not run rather than substituting a headless pass. Keep test failures and screenshot artifacts visible. This interface is an acceptance requirement, not an implemented feature yet.

## Revised priority: Native first, Plugin second (maintainer, 2026-12-02)

Forge CAD Remote supports two execution modes behind one Build command. Native is the default and first qualification target: embed RustPython and the exact Forge Step0040 source, run model compilation from the editor's memory, then use Forge's existing SolidCraft backend over standard MCP. No installed Forge plugin or system Python is required. Plugin mode is retained as a future alternative: submit source to the embedded plugin; do not extend the plugin MVP now. Keep the 0.53 qualification evidence and known strict diagnostic failure (#7) unchanged; no production plugin release.

Initial Native design: execute geometry in an explicitly isolated SolidCraft CLI headless session, save a native .sc result in a new private build directory, and open the completed design in a new tab of the specifically connected desktop. Never silently replace the active design, delete another tab, or apply a partially built model to it. This is a deliberate staging strategy until safe live multi-command transactions are qualified; no headless fallback for the desktop connection. Record output paths and retain results on disk so the desktop document has a valid file path. Each build creates a new result; replacing an earlier model is follow-on work. Compile trusted model source only; this is not a security sandbox for untrusted scripts. Reuse the native RustPython runtime without the WASM-specific entropy and stdlib patches. Validate source identity, native geometry, errors and UI control scenarios in CI.

## Implementation evidence (candidate)

The current command catalogue and dispatcher are shared by egui controls and inbound JSON-RPC. Local-only commands are explicitly marked (file dialogs and executable configuration); `app.commands` and `ui.state` expose command schemas, enabled state and rendered bounds. `execution.set_mode` selects Native or Plugin and invalidates the connection. Native embeds RustPython with frozen stdlib, a 103-file Step0040 inventory verified before compilation, and the same Forge EmbeddedConnector with a native MCP callback. A bounded worker runs in a separate process of the same executable; the staging session is not the selected desktop. Headless results are not a substitute for the live desktop gate. CI now runs the Linux native window and real SolidCraft scenario using the exact 0.53 host archive checksum; Windows and macOS compile/unit gates remain separate. Earlier pre-Native controller builds compiled on all three platforms; the Linux UI run failed because libxkbcommon-x11 was absent, now added to CI. Native-mode compile and end-to-end gates remain unqualified. The screenshot API, guarded remote file IO, and rebuild-in-place remain open.
