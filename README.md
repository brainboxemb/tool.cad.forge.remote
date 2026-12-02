# Forge CAD Remote

Native Rust companion editor for Forge CAD. First supported CAD host: SolidCraft 0.53.

## Step 0001 — experimental

Edit Python source, open/save local .py files, connect to a specific running SolidCraft desktop session and submit explicit builds. Two execution modes share one command catalogue, UI and control API:

- **Native (default):** RustPython 0.5 and Forge Step0040 are frozen into this application. No system Python or Forge plugin is needed to execute a model. The same executable runs a bounded child worker; Forge compiles the source in memory and drives an isolated SolidCraft CLI geometry session over standard MCP. On successful build the native .sc result is opened in a new tab in the selected desktop. The previous document is not replaced. This first staging implementation retains generated .sc files in unique temporary build directories; it does not yet update an existing tab or provide live step-by-step geometry. Use trusted local scripts only; no security sandbox is claimed.
- **Plugin (experimental/deferred):** sends source to the proposed Forge plugin MCP interface. Requires a matching plugin that is not yet available; discovery fails closed. No ongoing plugin UI work is required for Native mode.

Start SolidCraft with `solidcraft --control 7878` or configure its desktop control channel. Install the matching SolidCraft CLI. For a source build, run `python scripts/prepare_forge.py` (development-time only; verifies all pinned source blobs), then `cargo run` with Rust 1.99.1. Enter the path to the matching CLI and loopback port. Explicit Connect uses `solidcraft-cli mcp --connect 127.0.0.1:7878`; Native's isolated staging session deliberately uses `--headless`, never as a fallback for desktop connection. Build is explicit and requires a fresh document identity/revision. No automatic retry.

## Automation

Launch with a random 64-hex-character `FORGE_REMOTE_CONTROL_TOKEN` to enable the local JSON-RPC endpoint (disabled by default). Read `FORGE_REMOTE_CONTROL_PORT=<port>` from stdout; send one JSON line per connection to loopback with `jsonrpc`, `id`, `method`, `params` and `token`. `app.commands` discovers shared commands, their schemas and availability. `execution.set_mode {"mode":"native"}`, `editor.set_source`, `connection.connect`, `build.start`, `build.status` and `ui.state` are semantic commands. Trusted CLI path and port can be set before launch with `FORGE_REMOTE_CLI` and `FORGE_REMOTE_CAD_PORT`. No remote arbitrary executable selection or file paths yet. Screenshot and guarded remote file commands remain follow-on work.

UI: original neutral gray/blue light and dark styling, standard egui controls, no borrowed logos or interface artwork. ArtCraft/Craft Anything and SolidCraft are architectural references, not dependencies.

See docs/changes/0001-native-editor.md. The new Native runtime and desktop integration are candidates under CI, not a qualified release.
