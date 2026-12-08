# Developer manual — Forge CAD Remote

See the repository [design](https://github.com/brainboxemb/tool.cad.forge.remote/blob/dev/docs/design.md) for architecture, [handoff](https://github.com/brainboxemb/tool.cad.forge.remote/blob/dev/docs/handoff.md) for current pins and [plan](https://github.com/brainboxemb/tool.cad.forge.remote/blob/dev/docs/plan.md) for active milestones. For an extracted preview, its manifest is authoritative; repository dev may have advanced. This manual describes the current development branch, not every historical preview. No code change or new platform qualification is implied by these instructions.

## Prerequisites

| Requirement | Windows | Linux |
| --- | --- | --- |
| Git, Python 3.12 + pip | Required | Required |
| Rustup / Rust 1.99.1 | Required; see rust-toolchain.toml | Required; see rust-toolchain.toml |
| Native toolchain | MSVC C++ Build Tools, Windows SDK | C/C++ toolchain, linker |
| GUI | Native desktop | libxkbcommon-dev, libxkbcommon-x11-dev, libwayland-dev; runtime/GUI packages as listed in ci.yml |
| Runtime | Prepared by controller | libffi-dev as needed by configured action |
| Actual CAD tests | Matching SolidCraft 0.57.0 / CLI | Matching SolidCraft 0.57.0 / CLI |

Fast tests require no GUI, real CAD, provider login or system Forge install. Use a short local checkout path on Windows. Do not manually update locked dependencies. The build controller fetches the immutable runtime and, for relevant profiles, exact frozen Python source and host artifacts.

## Checkout and build

The same commands work in PowerShell and a Linux shell:

```sh
git clone https://github.com/brainboxemb/tool.cad.forge.remote.git
cd tool.cad.forge.remote
git switch dev
python -m pip install -r requirements-build.txt
python modules/ci/run.py --dry-run
python modules/ci/run.py --profile fast
python modules/ci/run.py --profile runtime
cargo build --locked --bin forge-cad-remote
```

The runtime profile prepares .deps/forge-runtime and frozen sources before Cargo runs. The last Cargo command builds the default native editor; it does not by itself prepare the embedded Assistant validation guest. Start `target/debug/forge-cad-remote.exe` on Windows or `target/debug/forge-cad-remote` on Linux. For host setup see [user manual](user_manual.md). A failed build is not permission to regenerate the lock. If the prepared runtime differs from the pin, remove .deps/forge-runtime explicitly after ensuring no local work is stored there, then repeat the controller action.

## Experimental Linux WASM Run

Run `python modules/ci/run.py --profile wasm-cad` on Linux with the configured host prerequisites. The action qualifies the matching execution-guest.json and WASM hash/ABI, all 44 unified ABI4 regression cases plus three exact shared native parity fixtures, actual generic Runtime/private CAD, owner publication and real X11 editor before producing `target/debug/forge-cad-remote` with the explicit `wasm-run-preview` feature. The controller supplies the exact embedded guest and execution manifest; do not select arbitrary WASM bytes or invoke the feature without these inputs. Both the application and private qualification consumer use the public execution feature; the historical fixed/dynamic guest harness remains in qualified Runtime history, not in Remote. The local editor grant additionally admits the qualified Simple Box parameter declarations and referenced dimensions; verify both original and height variant with read-only parameters. Default 4 KiB input and private transaction limits are unchanged. Check `--wasm-identity-json`, `build/wasm-editor-results.json`, `build/wasm-cad-verification.json` and the real screenshot `build/wasm-editor.png`. This standalone development profile is not the integrated package. Use integrated-preview on Linux or integrated-preview-win on Windows for the exact combined binary, with the linked validator, native and Assistant regressions and actual local WASM GUI/geometry. The integrated editor inventory additionally exercises three actual ACP-authored local Run cases (created, updated, prohibited CAD command), exact source revision/provenance, independent geometry and refusal with no publication. The ordinary fast and assistant-preview profiles remain available. On Linux, `python modules/ci/run.py --profile wasm-cad-private` runs all 44 private CAD regression cases plus the three exact shared native parity fixtures using the single product ABI 4 guest, without building either historical guest or the desktop, or producing a package. All CAD profiles use the same private case inventory and independent one-guest embedding guard. The complete integrated desktop gate remains separate. Its evidence explicitly marks desktop publication as not tested. On Windows the existing integrated editor identity gate is unchanged.

## Standard Cargo workspace

The root application uses the same workspace metadata convention as Forge Runtime. Version, license, edition and MSRV are inherited from root workspace.package; dependency constraints are in workspace.dependencies and Cargo.lock fixes resolution. Keep ordinary incremental builds in target/. The immutable .deps/forge-runtime checkout uses its own consolidated workspace and one lock for the native, guest and host crates. The test-only tests/wasm-cad crate consumes the staged host via an ordinary pinned Cargo Git dependency and has a separate lock; it is excluded from product builds. The temporary trusted native interpreter still requires checkout-local frozen inputs. Do not copy or concatenate locks during ordinary builds.

After preparing the pinned runtime once, ordinary core and desktop iterations can use standard Cargo commands:

```sh
cargo test --locked -p forge-cad-remote --no-default-features --lib
cargo build --locked -p forge-cad-remote --bin forge-cad-remote
```

The controller remains responsible for verified source/guest preparation, actual CAD tests, platform-specific packaging and acceptance evidence. It does not replace Cargo dependency resolution. See [Rust standard](https://github.com/brainboxemb/tool.cad.forge.remote/blob/dev/docs/rust_standard.md).

## Python infrastructure

The maintained Python tooling has four independent owners: build (configuration and pinned sources), CI (orchestration and reporting), release (inventories and packaging), and verification (real CAD, WASM and GUI/Assistant test drivers). See the [module map](https://github.com/brainboxemb/tool.cad.forge.remote/tree/dev/modules). Each owner has `src`, `tests`, `pyproject.toml`, `ci.yml` and a README. Frozen model and peer fixtures remain under `tests/fixtures`; the separately locked Rust harness remains under `tests/wasm-cad`.

Use the existing checkout launcher to run all Python suites and the pinned Ruff lint/format checks without Rust or CAD:

```sh
python modules/ci/run.py --profile plan
python modules/ci/run.py --profile python-style
```

For independent development, install the chosen owner's documented editable dependency closure in a clean Python 3.12 environment. The full tooling installation is `python -m pip install -e modules/build -e modules/verification -e modules/release -e modules/ci`; then `python -m buildctl.checks --module verification` selects that owner's tests. Normal CI uses the checkout launcher and the existing validate action, without starting separate runners per owner.

## Tests by responsibility

| Profile | Verifies | Requires |
| --- | --- | --- |
| plan | Python module tests, ownership, lint and format | Python |
| python-style | Python lint and format only | Python |
| fast | Controller, Rust core and deterministic MCP stub | Rust; pinned checkout only |
| ui / mcp-ui | Actual Linux editor; latter includes incoming MCP/Assistant GUI | Linux display/test packages |
| mcp-win | Windows-capable MCP/Assistant feature units and process tests | Matching platform |
| runtime | Embedded runtime/Forge, no CAD | Frozen sources, interpreter |
| validation-cross / validation-win | Actual worker, revisioned model grant and validation; no real CAD | WASM toolchain; Linux GUI or Windows secondary gate |
| linked-validation-cross / linked-validation-win | Direct Cargo host integration, embedded guest, actual isolated validation without sibling executable | WASM toolchain, Linux GUI or Windows process gates |
| native | Standalone worker + real CLI geometry and independent reopen | SolidCraft |
| staging-host-adapter / wasm-cad / wasm-cad-private | Experimental bounded adapter and synthetic/real staging gates; Linux private profile stops before desktop compilation | Linux, pinned CAD/runtime |
| full / platform | Native full Linux GUI / platform-native package | Real CAD; Linux display for full |
| assistant-preview / assistant-preview-win | Actual packaged Assistant, linked validation, native geometry; Linux GUI or Windows secondary gate | Exact runtime and CAD |
| integrated-preview / integrated-preview-win | Same exact executable: linked validation, native/Assistant, actual private WASM CAD, real local GUI and project publication, portable package | Linux X11 or interactive Windows desktop, exact Runtime and CAD |
| qualify | Linux full, then Windows/macOS native platform jobs in configured CI | All applicable dependencies |

Local invocation runs the selected action graph on the current machine, not a remote platform matrix. For Windows use native-capable profiles such as `mcp-win`, `validation-win`, `platform` or `assistant-preview-win`, not Linux X11 GUI scenarios. CI workflow dispatch can select platforms explicitly; the normal PR gate follows ci.yml.

```sh
python modules/ci/run.py --profile mcp-ui
python modules/ci/run.py --profile native
python modules/ci/run.py --profile assistant-preview
```

On Windows use the appropriate secondary profile in place of the Linux GUI profile. For ordinary targeted module iteration after fast preparation:

```sh
cargo test --locked --no-default-features --lib document_commands::tests
cargo test --locked --no-default-features --lib commands::tests
cargo test --locked --no-default-features --lib validation::tests
```

These are focused headless tests, not substitutes for complete actual GUI or native CAD gates. Keep source/permission ownership, bounded cancellation, negative cases and independent geometry evidence intact.

## Artifacts and diagnostics

The controller writes evidence under `build/`; the portable preview is under `build/preview/`. CI uploads evidence separately from preview packages. Select a green run with the actual required platform jobs. New Assistant packages contain one application executable and the exact embedded validation guest identity. Verify manifest, binary hash, validation-guest.json and validation-acceptance.json. The historical paired diagnostic profiles still use the separate worker; old packages remain immutable. Do not restore evidence from a cache as proof of a new run. New previews include `SHA256SUMS` for all packaged files except the checksum list itself. On Linux, run `sha256sum -c SHA256SUMS` in the extracted directory; on Windows, compare individual entries with `Get-FileHash -Algorithm SHA256 <file>`. Older previews may omit the checksum list. Checksums verify integrity, not authenticity or release authorization.

For a startup failure on Windows, run from PowerShell in the extracted directory:

```powershell
& .\forge-cad-remote.exe --version-json
Start-Process -FilePath .\forge-cad-remote.exe -Wait -RedirectStandardOutput remote-stdout.log -RedirectStandardError remote-stderr.log
```

On Linux: `./forge-cad-remote --version-json` and `./forge-cad-remote >remote-stdout.log 2>remote-stderr.log`. Report version manifest, failing step, bounded logs and minimal reproducible source. Never include tokens, credentials or private model data in public evidence.

## Optional local automation

The local JSON-RPC endpoint is off by default. Explicitly set a random 64-hex-character `FORGE_REMOTE_CONTROL_TOKEN` before launch; read the loopback port from stdout (`FORGE_REMOTE_CONTROL_PORT=<port>`). Send one JSON line per connection with jsonrpc, id, method, params and token. Discover actual schemas using app.commands. Example command IDs: editor.set_source, connection.connect, build.start, build.status, ui.state. Trusted CLI path and port may be set locally with FORGE_REMOTE_CLI and FORGE_REMOTE_CAD_PORT. No remote executable selection; local workspace grant required for remote file operations. Separate incoming HTTP MCP and ACP grants are described in [design](https://github.com/brainboxemb/tool.cad.forge.remote/blob/dev/docs/design.md). Do not confuse the control endpoint with the Assistant MCP server. Never log the token.

## Development and release

Read AGENTS, current handoff/design/plan and applicable change. Work from dev in a short-lived issue branch. Use ordinary modules and dependency injection, keep fast lightweight, select actual gate by changed behavior. Commit locks only for explicit dependency work. Update documentation and changelog in the same milestone; historical CI records go to log or change evidence. Record every requested active iteration, its actual observed elapsed time or unknown duration, target shortfall/interruption and reason, completed work/evidence, failures/retries, remaining gates and next action in [the development log](https://github.com/brainboxemb/tool.cad.forge.remote/blob/dev/docs/log.md) or linked durable issue record. CI elapsed is not active development time. See AGENTS.md; do not end at an ordinary checkpoint or use an automation as a substitute. Reconcile main/dev through normal qualified promotion. Release requires explicit authorization, complete license inventory, exact compatible runtime/Forge/CAD identities, actual integrated platform gates, manual acceptance record and checksummed packages. No versioned release has been authorized.

### Development build timing

Use the smallest relevant profile. The CI job summary and build/report.json show per-action and subprocess timings; build/runner-setup.json measures provisioning separately. Subprocess durations are included in action totals. Compare identical profile/target, source and cache state before interpreting a change. The fast gate includes controller and documentation checks, headless core and explicit MCP stub tests, not GUI, interpreter or CAD. See [measured reference](https://github.com/brainboxemb/tool.cad.forge.remote/blob/dev/docs/changes/0173-fast-gate-observability.md). Do not use reduced coverage to claim equivalent qualification.

### File transaction boundary

`file_worker` is a headless internal thread module, not a second executable. `file_ui` owns deferred command replies and close intent. Unit tests: `cargo test --locked --no-default-features --lib file_worker::tests`; `mcp-cross` covers the actual UI/control and Windows process/window regressions. A stale completion is rejected against the entire original Workspace; disk writes already performed are not rolled back. Do not retry an uncertain control result automatically.


### Windows private CAD staging qualification

`python modules/ci/run.py --profile staging-host-cross` qualifies the existing private staging adapter on Linux and Windows. Windows enables only `wasm-staging` (not GUI, incoming MCP or WASM execution), reuses the existing contained Job Object and common canonical workspace path rules, then executes actual native geometry/reopen, Unicode/space path and outside-path denial cases. This is a prerequisite, not Windows WASM Run or a portable preview.


## CI and promotion: one qualification per exact source

Normal work branches use the selected profile in build.yml (normally fast); a durable dev push executes the full ci.yml extended_profile on its configured platforms (Remote: assistant-preview / assistant-preview-win; Runtime: extended / validation-worker-extended-platform). Narrative-only changes may select the existing plan profile and do not qualify a new binary. No new profile, cache or artifact format is needed.

1. Merge the reviewed work branch into dev after its normal CI. Wait for the exact dev push CI to finish green. Record its run link.
2. Open a same-repository dev → main PR. The existing CI plan checks the event's exact main/dev parents and identical Git trees. It queries the GitHub CI workflow's latest push run for that exact dev SHA, requires successful plan, every configured platform and aggregate ci, the matching qualified-profile step in ci and the existing retained platform evidence artifacts. A successful lookup records the reused run ID in the plan log; verify/qualify jobs are skipped and aggregate ci checks this explicit reuse result. All missing, failed, stale, unavailable, different-tree, different-profile or untrusted PR evidence falls back to the existing full plan.
3. Review the exact base/head and green ci before a normal merge commit. Do not squash promotion or merge a changed head. No automatic merge or permission change. The maintainer reviews changes to CI policy before dev integration; exact source/tree includes the policy and pins, so evidence from a different policy/source cannot qualify the candidate. This is not a substitute for branch protection or protection against a malicious authorized maintainer.

Inputs: GitHub's PR event JSON, checked-out merge commit, root ci.yml plan, read-only GH_TOKEN and GitHub's existing Actions metadata. Output: optional promotion_run (exact successful DEV CI run ID) and normal aggregate ci status. No custom receipt files, new scripts, artifact downloads or external service. Explicit workflow dispatch and release-specific exact-main binary builds remain independent; do not relabel dev binaries as main. The previous Runtime diagnostic archive-audit prototype is not part of this path.

If the exact dev run was narrative-only, absent or expired, complete the full promotion qualification instead. No assertion or platform requirement is removed. Ordinary contributors cannot use a fork PR to obtain reuse. The actual CI procedure is in .github/workflows/ci.yml, and the small check belongs in the existing modules/ci/src/buildctl/ci_support.py.


## CBPF namespace

S117 uses the upstream `cbpf` import namespace, e.g. `from cbpf import Box`. Historical examples using `forge` refer to their original snapshots; current authored inputs use `cbpf`. Runtime pin and both locked Git host references must identify the same qualified revision. See [Change 0276](https://github.com/brainboxemb/tool.cad.forge.remote/blob/dev/docs/changes/0276-s117-solidcraft-057.md) for the candidate and [Change 0266](https://github.com/brainboxemb/tool.cad.forge.remote/blob/dev/docs/changes/0266-cbpf-step0110.md) for historical S110 evidence.

## Project Explorer and project validation verification

The headless fast profile covers the Explorer inventory and project descriptor parse, association and save behavior. The existing `ui` profile is required for GUI compilation and regression acceptance; the independent WASM CAD lock must also be validated because the project parser is a shared core dependency. Actual multi-file validation is exercised by the existing paired and linked validation profiles using the same project preprocessor as Run. The binary self-test checks the original project, an unsaved helper overlay, missing imports and recovery without exposing project results to the Assistant. Actual multi-file execution is covered by the Linux wasm-cad profile and the integrated-preview platform gates. Packaging rejects private-only or mismatched editor evidence. See [Change 0268](https://github.com/brainboxemb/tool.cad.forge.remote/blob/dev/docs/changes/0268-project-explorer.md).
