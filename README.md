# Forge CAD Remote

A native Rust document editor for ForgeScript with optional Assistant, model diagnostics and SolidCraft integration. Forge DEV defines the modeling API; the separately maintained shared Forge Runtime evaluates the source. Remote owns the application, user permissions and publication decisions. The target shared Runtime owns generic CAD transport and reusable trusted read-only SolidCraft inspection (Runtime #186); CBPF owns modeling commands. Existing Remote CAD adapters are transitional. See [architecture](docs/design.md).

## Current development baseline

The active development documentation is on [`dev`](https://github.com/brainboxemb/tool.cad.forge.remote/tree/dev/docs); `main` is a stable snapshot, not yet a qualified product release. The current development configuration targets CBPF Step0117, SolidCraft 0.57.0 and Rust 1.99.1 (see [ci.yml](ci.yml) and [handoff](docs/handoff.md)). Cargo version 0.1.0 is not a published release.

- Edit and save multiple ForgeScript documents; explicitly connect to SolidCraft and run trusted local source in a private geometry session. Verified output opens in a separate CAD tab.
- The Assistant preview adds a docked/native-window Assistant, session-scoped model authoring and isolated WASM syntax/model validation. Validation does not execute CAD. The qualified integrated preview uses one embedded WASM module and one shared compiled Runtime for validation and experimental CAD execution, without a sibling validation worker. Use the exact manifest and handoff, not a mixture of builds.
- Native execution is **trusted-only**, not a sandbox. The integrated experimental WASM preview permits an explicit local Run of a reviewed, bounded single-source Assistant model; Assistant/remote Run and native fallback are denied. General WASM CAD parity and Assistant-authored projects remain unqualified. No automatic execution on open.

For the last qualified preview and limitations see [handoff](docs/handoff.md). Download the corresponding complete platform ZIP from [Actions](https://github.com/brainboxemb/tool.cad.forge.remote/actions); artifacts may require GitHub sign-in. Do not mix binaries from different runs. Manual Windows acceptance remains separate.

## Documentation

| Document | Purpose |
| --- | --- |
| [User manual](docs/user_manual.md) | Download, start, edit, connect, Run, Assistant and troubleshooting |
| [Developer manual](docs/developer_manual.md) | Local build, tests, debugging and release preparation |
| [Software design](docs/design.md) | Current and target architecture, boundaries and permissions |
| [Rust standard](docs/rust_standard.md) | Shared standard and Remote-specific transition |
| [Python infrastructure](modules/README.md) | Build, CI, release and verification ownership, independent tests and style gate |
| [Development plan](docs/plan.md) | Forward milestones |
| [Handoff](docs/handoff.md) | Current exact pins, next actions and blockers |
| [Development log](docs/log.md) | Historical qualification evidence |
| [Changes](docs/change-index.md) / [changelog](CHANGELOG.md) | Individual design changes / product history |
| [Release and distribution](docs/release.md) | Version, qualification, compatibility and license obligations |
| [Agent instructions](AGENTS.md) | Development and qualification rules |

## Local development

```sh
git clone https://github.com/brainboxemb/tool.cad.forge.remote.git
cd tool.cad.forge.remote
git switch dev
python -m pip install -r requirements-build.txt
python modules/ci/run.py --dry-run
python modules/ci/run.py --profile fast
```

Install Rust 1.99.1 and native build tools first. The fast profile runs controller, core and explicit MCP stub tests without a GUI, interpreter, frozen Python download or actual CAD. Choose other profiles from the developer manual; do not generate a new lock outside an explicit dependency change. Stable build policy is `ci.yml`; `build.yml` selects the profile.

## License

[MIT](LICENSE) for original project contributions. [Third-party notices](NOTICE.md) and [license texts](LICENSES/) retain upstream attribution; full binary distribution inventory remains a release prerequisite.
