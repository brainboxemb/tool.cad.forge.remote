# Assistant ACP foundation (#72)

Refs #68/#11. Approved continuation 2026-12-03. Candidate isolated milestone; not a user-visible Assistant yet.

## Upstream reuse inventory

Source: tangency-labs/solidcraft at 30cb37341da7f449eaa1e6c42f7ba6585467d1c7. Workspace advertises MIT OR Apache-2.0; choose MIT for adapted wire helpers and retain the original copyright/license in LICENSES/solidcraft-MIT.txt. Keep independent brand. Both use egui 0.37, but SolidCraft patches its own vendored egui and panel.rs depends on its ui_kit, theme, localization, engine and app. Do not copy the full panel or import its CAD engine. Adapt patterns and reuse portable code. Upstream ACP wire uses serde_json and serde derives; the Remote core already has serde_json 1; remove serialization derives not needed here, no new lock dependencies. Upstream process.rs uses Unix nix and Windows process tree cleanup; not yet compatible with the current bounded transport qualification. Do not spawn a real agent in this milestone. SDK comparison remains open for later transport: upstream itself implements the wire directly, so reuse its protocol builders instead of introducing a duplicate wire stack or a new dependency in the fast gate.

## Boundary

The isolated Session models handshake, new session, text prompt, streaming text and status, cancellation, failure, bounded event storage and exact response IDs. No GUI, process, network, credentials, file/terminal capabilities, actual MCP attachment, source mutation or run. Every agent permission question receives cancelled; unsupported client requests return method-not-found. Agent text/title never grants privileges. No source context in the prompt unless explicitly supplied by a future owner. No raw payload logs. Config parsing is upstream-compatible data only; not connected to model settings yet.

The future process transport must implement strict bounded JSON framing (including duplicate keys), isolated transport per session, timeout, cancellation/drain and process tree lifecycle. ACP updates have no turn ID; do not allow stale prior-turn updates from an undrained stream to enter a subsequent prompt. Current state is a protocol prototype only. Future MCP tools must reuse owner bridge, revision/grant checks and proposal review, not bypass them. No automatic arbitrary Python execution. Real agents have their own OS permissions independent of ACP; do not advertise ACP as a sandbox.

## Acceptance

Fast Linux core tests for handshake/version, exact IDs, stale-session updates, stream/cancel, denied permission/file calls, malformed envelopes, text/event bounds and config options. No runtime, preview or package change. Actual deterministic ACP process, UI, real client interoperability and Windows qualification remain pending. No claim that tests have passed until CI evidence is checked.

2026-12-03 — #72 exact head 7eeecea887ae9b9d265cc4a790d1351dad5231a5 passed Linux fast 47107656045, job 144257632715: 27 controller, 66 core (five new Assistant tests), four explicit stdio; evidence artifact 15720426987. Merged #73 to dev at f51aa583ff7767fe5d4fe41861cbbcf4238d41ca. No real process, GUI or Windows qualification.
