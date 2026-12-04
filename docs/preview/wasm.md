# Forge CAD Remote — experimental Windows WASM developer preview

This is a separate, opt-in developer build, not a release and not a replacement for the ordinary Native/Assistant preview. The Native runtime and Assistant are not included. No installer or Python development environment is needed for this executable. Install and start the separately distributed SolidCraft 0.54.1 desktop and its matching CLI.

1. Extract the entire ZIP into a local folder.
2. Start forge-cad-remote.exe. Select **WASM (experimental)** in the execution-mode selector (the default selection has not changed).
3. Set the absolute path to solidcraft-cli.exe and the port of the running SolidCraft desktop. Click Connect.
4. Open examples/simple-box.py or examples/csg-cube.py and click Run. Successful execution creates a separate CAD tab. Inspect Parameters, Runs and Communication.
5. The parameter table is read-only in this candidate. Edit the numeric source parameter and Run again; other CAD operations may be refused. No native fallback or Assistant-origin Run.

The manifest binds the executable and embedded guest to the actual automated Windows qualification. Manual acceptance and complete third-party distribution review remain open; this is a developer artifact only. Preserve original models and the ordinary preview. See user_manual.md and developer_manual.md, and verify SHA256SUMS before use.
