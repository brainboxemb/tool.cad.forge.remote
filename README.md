# Forge CAD Remote

A native Rust companion editor for the Forge plugin. First CAD host: SolidCraft 0.53.

## Step 0001 — experimental

Edit Python source, open/save local .py files, connect to a specific running SolidCraft desktop session and submit explicit builds to the Forge plugin. No Python runtime, Forge library or CAD engine in this application. No automatic builds or headless fallback.

Start SolidCraft with `solidcraft --control 7878` or configure its desktop control channel. Install the matching Forge preview plugin. Run `cargo run` with Rust 1.99.1; enter the path to the matching `solidcraft-cli` and the loopback port. Connect uses `solidcraft-cli mcp --connect 127.0.0.1:7878`. The app refuses to build unless the expected status and build tools are present and a document token was returned. Use a disposable empty design. No automatic retry.

The plugin API below is a proposed integration contract, not yet qualified. Until the plugin implements it, the editor works locally and reports the missing tools. The desktop bridge grants the MCP process the host's normal authority; this client itself only calls the named Forge tools.

UI: original neutral gray/blue light and dark styling, standard egui controls, no borrowed logos or interface artwork. ArtCraft/Craft Anything and SolidCraft are architectural references, not dependencies. eframe/egui 0.37 with wgpu; investigate UI-kit reuse only if worthwhile. Own branding.

See docs/changes/0001-native-editor.md. No release yet.
