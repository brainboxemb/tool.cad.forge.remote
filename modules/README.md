# Remote Python infrastructure

Four owned Python distributions share the `buildctl` namespace; verification also owns `remote_qualification`. Each has source, tests, metadata and its own CI declaration. Root `ci.yml` remains the authoritative action graph; owner declarations describe impact, not extra CI jobs. The shared checkout launcher and two direct shared workflow scripts retain their existing paths.

| Owner | Scope | Direct local dependencies |
| --- | --- | --- |
| [build](build/README.md) | Build configuration, immutable source preparation, SolidCraft host, identity | None |
| [verification](verification/README.md) | Native CAD, WASM, GUI, MCP, Assistant and validation drivers | build |
| [release](release/README.md) | Preview packaging, inventory, checksums and dependency licenses | build, verification |
| [ci](ci/README.md) | Dispatch, orchestration, runner setup, reporting | build, verification, release |

Run the complete tooling test gate with `python modules/ci/run.py --profile plan`. The current Rust, SolidCraft and actual GUI/native qualification gates retain their behavior. Product fixtures and the isolated Rust WASM harness remain under root `tests/`; maintained Python test drivers now execute as modules. `test-relocation.json` tracks all 89 original unittest identities and the moved product harnesses.

Use `python -m buildctl.checks --module build` in the installed environment to run one owner; substitute the desired module ID. Use `python modules/ci/run.py --profile python-style` for the maintained tooling lint/format gate. The existing validate action enforces it in fast and extended qualification without adding any runner startup. Ruff uses the same pinned version and Google-style configuration as Runtime. Frozen CAD sources and peer fixtures are excluded.
