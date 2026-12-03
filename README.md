# Forge CAD Remote

Native Rust companion editor for Forge CAD. First supported CAD host: SolidCraft 0.53.

## Manuals

- [User manual](docs/user_manual.md) — portable preview, startup and manual acceptance.
- [Developer manual](docs/developer_manual.md) — build, architecture, CI and control API.

## Step 0001 — experimental

Edit Python source, open/save local .py files, connect to a specific running SolidCraft desktop session and submit explicit builds. Two execution modes share one command catalogue, UI and control API:

- **Native (default):** The pinned `forge-runtime` Rust library embeds RustPython and Forge Step0040 into this application. No system Python or Forge plugin is needed to execute a model. The same executable runs a bounded child worker; Forge compiles the source in memory and drives an isolated SolidCraft CLI geometry session over standard MCP. On successful build the native .sc result is opened in a new tab in the selected desktop. The previous document is not replaced. This first staging implementation retains generated .sc files in unique temporary build directories; it does not yet update an existing tab or provide live step-by-step geometry. Use trusted local scripts only. Native uses the same minimal frozen standard library as the shared runtime. It is not a security sandbox; use trusted source only.
- **Plugin (experimental/deferred):** sends source to the proposed Forge plugin MCP interface. Requires a matching plugin that is not yet available; discovery fails closed. No ongoing plugin UI work is required for Native mode.

Start SolidCraft with `solidcraft --control 27878` or configure its desktop control channel. Install the matching SolidCraft CLI. For a source build, use the build controller below, then run `cargo run --locked` with Rust 1.99.1. Enter the path to the matching CLI and loopback port. Explicit Connect uses `solidcraft-cli mcp --connect 127.0.0.1:27878 --structured --all-tools`; Native's isolated staging session deliberately uses `--headless`, never as a fallback for desktop connection. Run is explicit and checks the verified document identity/revision before staging and publication. After verified Native publication the connection is refreshed; opening source does not disconnect. No automatic retry.

## Automation

Launch with a random 64-hex-character `FORGE_REMOTE_CONTROL_TOKEN` to enable the local JSON-RPC endpoint (disabled by default). Read `FORGE_REMOTE_CONTROL_PORT=<port>` from stdout; send one JSON line per connection to loopback with `jsonrpc`, `id`, `method`, `params` and `token`. `app.commands` discovers shared commands, their schemas and availability. `execution.set_mode {"mode":"native"}`, `editor.set_source`, `connection.connect`, `build.start`, `build.status` and `ui.state` are semantic commands. Trusted CLI path and port can be set before launch with `FORGE_REMOTE_CLI` and `FORGE_REMOTE_CAD_PORT`. Remote executable selection is prohibited. File commands require an explicitly granted private workspace and never overwrite. Screenshot capture and guarded file commands are implementation candidates, not qualified.

UI: original neutral gray/blue light and dark styling, standard egui controls, no borrowed logos or interface artwork. ArtCraft/Craft Anything and SolidCraft are architectural references, not dependencies.

See docs/changes/0001-native-editor.md. The first automated Linux/Windows portable preview passed in run 46925581185. Windows platform qualification and manual GUI acceptance are separate gates; this is not a qualified release. See [Windows manual acceptance record](docs/acceptance/windows-preview.md).

## Development and CI

Install build dependencies: `python -m pip install -r requirements-build.txt`.

- `python modules/ci/run.py --dry-run` — inspect the default plan.
- `python modules/ci/run.py --profile fast` — controller, core units and MCP stdio stub; fetches the small pinned library checkout for Cargo resolution but no frozen Python sources, interpreter build, GUI or CAD downloads.
- `python modules/ci/run.py --profile ui` — Linux actual editor without embedded runtime.
- `python modules/ci/run.py --profile runtime` — embedded Python/Forge tests, no GUI or CAD host.
- `python modules/ci/run.py --profile native` — actual CLI geometry with standalone worker.
- `python modules/ci/run.py --profile full` — full Linux desktop acceptance.
- `python modules/ci/run.py --profile qualify` — local Linux full gate; CI then qualifies Windows/macOS with the same lock.

Select the profile by editing root build.yml; workflow dispatch can explicitly override it. PR titles do not select builds. Default is fast; preview schedules Windows after full Linux acceptance, qualify adds macOS. See [plan](docs/plan.md), [handoff](docs/handoff.md), [process change](docs/changes/0002-build-process.md), and [AGENTS.md](AGENTS.md).

The checked-in root `ci.yml` defines durable build policy; `build.yml` only selects a profile. The GitHub workflow and local composite action are shared in structure with the other Forge Rust repository. The Python entry point is `modules/ci/run.py`.

The shared runtime checkout is pinned by commit in root ci.yml, obtained in `.deps/forge-runtime` and prepared through its own build controller. The app owns the isolated CAD transport and process lifetime; no duplicate interpreter or Python runner remains. The development-only preview branch must not be published before its exact runtime pin and Linux native/desktop gates pass.

## License

Forge CAD Remote is licensed under the [MIT License](LICENSE). See [third-party source attribution](NOTICE.md); third-party material retains its applicable licenses.
