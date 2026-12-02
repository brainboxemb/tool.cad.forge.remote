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
