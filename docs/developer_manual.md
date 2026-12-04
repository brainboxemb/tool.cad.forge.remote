# Developer manual — Forge CAD Remote

## Scope and architecture

Experimental Native desktop companion. Rust/egui owns UI, document state, execution lifecycle and control transport. The pinned shared `forge-runtime` owns RustPython, frozen Forge, compilation and structured diagnostics. Native execution uses the same executable as a child worker; it stages geometry in an isolated SolidCraft CLI process, then opens the successful .sc file in the selected desktop. No duplicate Python runtime, no fallback to headless for the desktop connection, no automatic retries. Native scripts are trusted code, not sandboxed. Plugin mode is deferred.

| Location | Responsibility |
| --- | --- |
| src/main.rs, commands.rs | UI and common semantic command catalogue |
| src/document.rs, document_io.rs | Source revision, dirty state and file guards |
| src/control.rs | Opt-in authenticated local JSON-RPC |
| src/execution.rs, mcp.rs, native.rs | Lifecycle, host transport and worker adapter |
| ci.yml | Durable build policy and exact runtime/host pins |
| build.yml | Active profile selection |
| modules/ci/src/buildctl | Project-specific Python build modules |
| tests/native_worker.py, native_control.py | Independent native geometry and desktop acceptance |
| docs/plan.md, docs/handoff.md | Current stage and verified evidence |

## Source checkout and build

Use Git, Python 3.12 with pip, Rust 1.99.1 (rust-toolchain.toml), a native compiler/linker (MSVC C++ build tools and Windows SDK on Windows), and matching SolidCraft 0.53.0 for real host tests. Linux desktop builds also require the packages listed in ci.yml. Use a short local checkout path on Windows. Do not silently regenerate Cargo.lock.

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

The runtime profile prepares the immutable shared checkout at .deps/forge-runtime and its frozen sources before Cargo runs. Launch target/debug/forge-cad-remote.exe on Windows or target/debug/forge-cad-remote on Linux; alternatively use cargo run --locked. See user_manual.md for host startup. A portable binary consumer needs neither Rust nor Python.

## CI gates and artifacts

| Profile | Purpose |
| --- | --- |
| plan | Python controller/configuration tests |
| fast | Locked core and explicit MCP stub tests; no GUI or interpreter compilation |
| ui | Linux editor-only test using X11 and a stub |
| runtime | Embedded runtime and adapter tests |
| native | Standalone worker plus independently reopened CAD geometry |
| full | Exact desktop executable, real geometry, Linux GUI acceptance and packaging |
| platform | Native executable and geometry plus packaging on one platform |
| preview | Linux full first, then Windows platform in CI |
| qualify | Linux full first, then Windows and macOS in CI |

```sh
python modules/ci/run.py --profile native
# Linux only:
python modules/ci/run.py --profile full
# Windows local (no Linux GUI scenario):
python modules/ci/run.py --profile platform
```

Local profile selection does not launch a CI matrix. CI reads root build.yml; workflow dispatch may override it. Keep the generic GitHub workflow and action aligned with the runtime repository. Inspect build/report.json, build/logs/, native-headless-evidence.json, native-control.json and actual screenshots when available. build/preview/ contains the exact tested debug executable and its manifest. The Windows GUI still requires manual acceptance. Never infer CAD success from a stub or a GUI pass from headless geometry.

## Remote Control API (optional, local development)

This is the Remote editor API, distinct from SolidCraft's desktop control/MCP connection. It is disabled without a random 64-hex-character FORGE_REMOTE_CONTROL_TOKEN. Bind is IPv4 loopback only; read FORGE_REMOTE_CONTROL_PORT from redirected stdout (Windows GUI subsystem) or the launching terminal on Linux. Optional environment variables: FORGE_REMOTE_CLI, FORGE_REMOTE_CAD_PORT and FORGE_REMOTE_WORKSPACE (existing private directory). Configure executable paths locally only. Never expose the endpoint or share its token.

Example launch in PowerShell from the portable directory:

```powershell
$bytes = New-Object byte[] 32
$rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
$rng.GetBytes($bytes)
$rng.Dispose()
$env:FORGE_REMOTE_CONTROL_TOKEN = -join ($bytes | ForEach-Object { $_.ToString('x2') })
$env:FORGE_REMOTE_CLI = 'C:\pad\naar\solidcraft-cli.exe'
$env:FORGE_REMOTE_CAD_PORT = '27878'
Start-Process .\forge-cad-remote.exe -RedirectStandardOutput .\remote-stdout.log -RedirectStandardError .\remote-stderr.log
# Inspect remote-stdout.log for FORGE_REMOTE_CONTROL_PORT.
```

Use one UTF-8 JSON request line per TCP connection to 127.0.0.1 and the emitted Remote control port. Example client (Python standard library; use the actual port and token from your launch environment):

```python
import json
import os
import socket

def rpc(port, method, params=None):
    request = {
        "jsonrpc": "2.0", "id": 1, "method": method,
        "params": params or {},
        "token": os.environ["FORGE_REMOTE_CONTROL_TOKEN"],
    }
    with socket.create_connection(("127.0.0.1", port), timeout=5) as conn:
        conn.sendall((json.dumps(request) + "\n").encode("utf-8"))
        with conn.makefile("rb") as stream:
            response = json.loads(stream.readline())
    if "error" in response:
        raise RuntimeError(response["error"])
    return response["result"]
```

Start with app.info and app.commands; the latter returns current availability and input schemas. editor.get_source returns source, revision and dirty state. editor.set_source requires source, expected_revision and replace_dirty. execution.set_mode takes mode ("native" or "plugin"). connection.connect and build.start accept empty params; poll connection.status and build.status for asynchronous outcomes. Build must be explicit, connected and have nonempty source. Native publication refreshes the revision token only if the new active tab is observed consistently; failure or unexpected desktop change still requires explicit reconnect. Plugin mode retains its original one-shot guard. ui.state exposes control state, ui.set_theme takes dark, ui.screenshot and ui.screenshot_status support capture where implemented. A timed-out mutation has unknown outcome; inspect state before any further action. File commands need the workspace grant, simple .py filenames, no symlinks or traversal, no remote overwrite, max source 64 KiB.

## Development practice

Keep main/dev permanent, use short-lived issue branches into dev, document changes and retain test evidence before acceptance. Keep public API before private helpers, and project-specific build logic outside the generic workflow. Use exact runtime revision and committed Cargo.lock. Windows/macOS GUI parity, installer, live tab update and plugin/WASM are separate later work. Report failures with exact commit, profile, logs and reproduction. The manuals describe the current intended preview workflow; CI evidence and manual acceptance remain authoritative.

## First preview feedback

The visible button is Run; the stable control IDs build.start and build.status remain unchanged. The configured default CAD port is 27878. Communication is a bounded per-operation metadata trace (200 events, 240 characters each), with staging worker events merged into the parent operation. It intentionally excludes raw payloads and credentials; CLI stderr on transport failure is bounded and redacted. Parameters shows a verified user-parameter snapshot from the actual desktop. Independent numeric inputs can be edited locally and applied to a newly validated CAD tab; derived inputs remain read-only. Source execution on file open and automatic runs remain disabled.

The Linux desktop acceptance uses a host-generated token file in an isolated control directory, not an injected authentication token. A connection attempt before host startup must fail with the actual endpoint in a copyable diagnostic. Both native worker platform gates verify the bounded staging trace and independently query user parameters before the existing parameter recompute check. The GUI opens the same independently tested parameter_box.py fixture and compares its snapshot against a second direct desktop query.

The portable archive includes the exact checkout CHANGELOG.md alongside both manuals and the qualified binary. The manifest commit identifies the preview; do not infer a production release from the Cargo package version.

Workspace (src/workspace.rs) owns independent source tabs and a monotonic active revision. editor.tabs, editor.new, editor.select_tab and editor.close_tab extend the existing API; editor.save is local-only, editor.save_as retains no-clobber remote workspace rules. A stale revision cannot edit another tab. The build controller embeds the short Git revision from the actual checkout; direct Cargo builds show local build. Package version is not a release declaration.

The native title displays the package version and checkout revision without changing the stable eframe application ID. --version reports the same identity without opening a window. The package manifest includes the Cargo version. The authenticated local controller may access open editor tabs; the optional workspace grant restricts direct filesystem operations, not the already-open source workspace.

Windows uses the GUI subsystem for the desktop executable. Child CLI and worker launches use CREATE_NO_WINDOW without changing redirected stdin/stdout/stderr. Native Windows acceptance checks the PE subsystem and real worker JSON/geometry; manual acceptance checks actual window behavior. For developer control discovery use redirected stdout, not an assumed attached console.

The diagnostics dock uses an exact-height egui panel with explicit visible pointer grip, bounded preferred expanded height, collapse/expand toggle and available-space-filling scroll content. The UI acceptance checks actual collapse, restore and pointer resizing. Native title bar remains OS-managed; no duplicate app heading.

The menu uses the existing command dispatcher and egui viewport clipboard requests directed at the source editor. Theme selection shares one style function, including contrast-aware selection colors and consistent spacing. The primary Run button has an accent only while enabled; disabled execution remains visibly disabled.

## Independent platform builds

Actions → CI remains the normal configured qualification from build.yml. Actions → Build → Run workflow is independent: select a branch, platform (linux, windows, linux-windows, all), and compatible profile. Use preview for Windows or Linux+Windows, qualify for all. Every selected runner executes its own complete plan; no planning runner or Linux prerequisite. Unsupported combinations fail explicitly. The Build workflow cannot replace required CI checks.

For an open PR, explicitly adding a label also triggers the independent Build workflow once: build:linux follows build.yml on Linux; build:windows and build:linux-windows select preview; build:all selects qualify. Remove and re-add the label to request another build. Ordinary PR events still use CI, and independent builds never cancel CI. For a full qualification retain matching revision evidence for every required gate. Publication can be independent of compilation where applicable; no Pages publication is implemented here.

Combined full/platform profiles run the runtime library tests with the same default desktop feature graph as the desktop binary. This avoids rebuilding shared dependencies for a second feature graph; standalone runtime and native profiles retain native-runtime-only features. The core-only tests, stub tests, real CAD checks and desktop tests remain required. Compare per-action timings and actual test counts before accepting the optimization.

Cache scope matters: GitHub pull_request caches are scoped to that PR merge ref, so a warm PR does not guarantee a warm subsequent PR. After the generic dispatch workflow is on the default branch, a trusted explicit preview build on main can warm its per-platform caches for subsequent PRs. Do not expose secrets, switch to pull_request_target with untrusted checkout, or loosen cache isolation to improve hit rate. Cache hit/miss and compile times are separate from runner queue time.

## Development build identity

The build controller creates build/build-identity.json from the actual checked-out Remote and pinned Runtime source inventory. The executable embeds the same JSON; packaging compares --version-json against that identity and rejects mismatches. About and app.info expose it, including archive_id, run ID and attempt. BUILD_ID.txt gives the unique archive identifier even when GitHub's artifact display name is generic. Untracked local Cargo builds explicitly report unknown values, not the current dev branch. No release tag is implied.

## Forge Remote workbench palettes

`src/theme.rs` owns the independent graphite and daylight semantic palettes. Dark uses charcoal/slate surfaces and a bright teal primary action; light uses cool mineral surfaces and deep teal. Preserve qualified spacing/layout and native title bar. Contrast tests cover primary and secondary text across all five backgrounds, semantic status/link colors across panel/header/field and action/selection foregrounds. Actual desktop acceptance captures native-editor.png and native-editor-dark.png. Historical SolidCraft palette reference remains documented in NOTICE.md; no upstream artwork.

Step0050: shared runtime 33f69016bb117672c11a13cebaa797bf83cb382a is tree-identical to independently qualified c33e09bf (Linux 46973271206, Windows 46973281509). Native acceptance now retains all six prior cases and adds three actual slot cuts, including both curved constructors, with independently reopened SolidCraft geometry and analytic volume checks. No change to SolidCraft 0.53 or Cargo dependency versions.

## Rust cache identity

The CI action creates a deterministic, isolated RUSTUP_HOME under the disposable runner temporary directory, installs the configured Rust compiler, and checks that no unrelated installed toolchain can influence the Rust cache key. Local builds and developer toolchains are unaffected. The cache still uses the normal compiler/host, lock and environment hashes. PR-ref scope remains separate; benchmark reuse on the same ref and after trusted default-branch cache warming. No dependency or consumer pin is changed.

## Observed connected host identity (#23)

SolidCraft v0.53.0 `crates/mcp/src/tools.rs` advertises a read-only `version` tool, delegated to the selected backend's `ui.help`. This reports the actual desktop when `mode == app`; `initialize.serverInfo` identifies the CLI MCP server and cannot prove the desktop version. Record bounded optional version/commit values in the verified connection token, refresh after publication before final revision confirmation, clear on failure or configuration changes. Do not query on each frame, gate model execution on version equality, persist live values in the package manifest, or expose diagnostics/credentials. Missing or malformed optional version responses remain unavailable. Core/stdio tests cover missing/headless/malformed tool responses. The full actual GUI gate compares the observed value with direct `ui.help` independently before and after runs. Windows visual acceptance remains manual.

Window close is an explicit local modal; the native close event is cancelled only until the user chooses or the active operation completes. Source-changing remote commands are disabled during the prompt. Save all restores active tab selection and does not discard unsaved tabs on failure. X11 acceptance sends WM_DELETE_WINDOW and verifies cancel, discard and clean exit on the actual editor; Windows close behavior remains manual acceptance. Busy and native save-dialog failure scenarios need further end-to-end coverage.

Prepared follow-up acceptance for #21: test a deterministic in-flight stub request via a bounded fixture handshake, verify the close modal cannot discard or save while busy and cannot mutate source via RPC, cancel and release the worker. Exercise actual save failure by replacing a fixture destination with a directory; verify the modal and dirty source remain and restore the fixture. The stub scenario is UI lifecycle evidence only, not a CAD geometry test. Windows title-bar behavior is still manual acceptance.

Prepared actual About acceptance: use native pointer input to open Help > About, capture the real window, copy the displayed build identity through the system clipboard and compare the entire JSON to --version-json/app.info. Explicit Close restores the editor. This is additional UI coverage and not yet qualified.

Parameter editing foundation (#26): src/parameters.rs is a pure revision-bound draft, not an execution path. It permits independent numeric literal inputs in their current display unit and generates a bounded named changes map. Derived, read-only and malformed values cannot be changed through the draft. See docs/changes/0026-edit-generated-parameters.md for the staged-copy publication and qualification design; this draft-only slice was superseded by the staged-edit UI in #28.

Parameter staging worker (#26): operation parameter_edit is a local private worker path, not a control/RPC command. Its inputs are a bounded source.sc inside the dedicated workspace, exact parameter snapshot and binding, and numeric changes. It never uses desktop MCP. Validates reopened and post-edit rows, refuses reported feature errors or invalid solids, saves edited.sc without overwrite and reopens for persistence verification. No UI action or live publication yet. Native tests verify unchanged original bytes and independent geometry; no claim of qualification until green.

Native stage run 46986092922: valid width edit, independent save/reopen and derived refusal passed. The proposed invalid width=0 test was wrong: SolidCraft permits the two resulting negative box dimensions as reversed extents, producing a valid 180 mm³ solid. Use height=0 instead to exercise a degenerate solid/rebuild failure. No weakened geometry guard. Rerun before acceptance.

Parameter UI integration: the native builder captures a bounded immutable 16 MiB design snapshot before publishing; BuildOutput transfers private Arc bytes only to Execution, never JSON or RPC. Draft binds source tab/revision to the verified CAD token. Work::EditParameters reuses bounded local worker, verifies current desktop token before and after staging, then uses new-tab publication only. Revalidate edited parameters after publication. Unverified results clear the binding; no automatic retry. Pending drafts block context changes until Apply/Revert; close prompts explicitly disclose discard. Actual GUI tests exercise numeric edit, revert, apply, source preservation, original tab and measured edited solid. No in-place edits or Python rewrite. This candidate needs full qualification.

## Step0056 acceptance

The shared runtime pin is 28d0d5b78420bfc31dd6319f6dfb4d4b76e65d62 (32 IR fixture pairs qualified on Linux and Windows). Remote native acceptance adds the exact upstream Plate and Bracket models, Hole Face and Face Through. Both consumer models must pass independent saved-file geometry, hole centers, full user parameter table, batch-edit persistence and original file preservation. A runtime pass is not a native geometry pass. Windows GUI remains a separate manual gate.

## Incoming MCP semantic core (development only)

`src/mcp_server.rs` is a transport-independent read-only gateway. It is not connected to the UI or a network listener. It projects only reviewed fields from existing commands, requires an explicit grant bound to the exact active source tab/revision, and rechecks the grant generation on UI-thread dispatch. Source or grant changes invalidate queued reads. No SDK, listener, arbitrary source execution, or untrusted Python is enabled. Run/parameter reporting requires a separate run-bound contract. Existing outgoing SolidCraft MCP and local control API are unchanged.

The isolated `mcp-sdk` profile uses the exact RMCP 3.12.1 candidate and a test-only loopback listener with a synthetic tool, exercising both MCP protocol revisions and the actual HTTP admission policy. See experiments/mcp-sdk/README.md and evidence 47065779782. This is not a running product MCP endpoint.

## Optional incoming MCP desktop adapter

The development-only `incoming-mcp` feature uses RMCP over bounded HTTP/1 on exact IPv4 loopback; the UI owner grants metadata or an exact source binding. `src/incoming_mcp.rs` handles transport only; `src/incoming_mcp_ui.rs` owns local grant controls and lifecycle. `mcp_bridge` and `mcp_server` retain read dispatch and revocation checks. The listener is not the existing trusted test control RPC, does not execute or edit Python, and is off by default. The `mcp-ui` profile runs the regular editor regression and then independent HTTP/real pointer and clipboard scenarios against the optional-feature binary. Native preview and runtime pin remain unchanged. No packaging or production sandbox qualification follows merely from this gate.

Scoped Linux development gate passed: 47072535889 (28 real MCP/HTTP cases including actual GUI and parser limits); evidence 15702088815. This does not qualify Windows, Native CAD or untrusted execution. Default build remains fast.

### Optional MCP proposal review
The optional incoming-mcp feature reuses the bounded ReadOwner queue and ProposalOwner exact-revision contract. Only the local pointer review dispatches SetSource after revocation and listener shutdown. Workspace origin blocks Build for the live tab and session-tracked saved paths; it is not persistent provenance, a sandbox, or an OS security boundary. The mcp-ui profile runs independent HTTP and actual pointer/clipboard tests; core tests cover the source guard. No new preview or runtime pin was selected.

## Step0061 development checkpoint

Shared runtime fcfbad980014669c83bb50e21754c00ee3f439f1, SolidCraft target 0.54.1. Combined consumer profile qualifies the actual Linux desktop and native Windows binary without packaging. All 17 native cases include direct Plate/Vent feature pattern, staged eight-parameter Vent batch and independent body-pattern centers. Existing Step0056 packaged preview remains unchanged. Windows GUI still requires manual acceptance.

## Step0062 development checkpoint

Shared runtime 6d8f01ce9cd88b8aba9d85abb79ce0421e26a360. The 18 native consumer cases passed both Linux and Windows; Bolted Flange independently verified after each staged parameter edit and batch, including through rays and cylindrical wall geometry. Linux real desktop passed on the qualified head before the disjoint Comment/Uncomment integration. Integrated UI/consumer regression and Windows GUI acceptance remain separate before preview; no new package.

## Source-visible editor regions

Region discovery/transform is pure core code in `src/editor_regions.rs`, independent of the runtime. Conservative top-level lexical scanning, revision-bound checkbox IDs by opening line, and existing SetSource dispatcher preserve source provenance and stale MCP grant semantics. Disabled sections use explicit marker plus `#| ` on every physical body line. No sidecar/preprocessor. Real Linux pointer/keyboard and CPython saved-file parity qualified at 47094205578. Integrated native/MCP and Windows GUI qualification remain separate. First scope intentionally excludes nested/indented/interpolated-string constructs.

## MCP Agent activity (#68)

ReadOwner records only fixed operation/outcome labels at owner dispatch with a monotonic sequence and 64-row cap. No request arguments, response data or token, no raw unknown tool name. Local window renders the active grant and history; the existing authenticated local test control exposes only the same metadata. A completed owner operation may still fail transport delivery. HTTP admission denials and pre-dispatch failures are outside this first view. Optional real Linux GUI qualification 47103737854; no permission or release change.

## Assistant setup discovery (#76)

Optional incoming-mcp development UI only. Explicit refresh invokes a bounded filesystem-only scan on a worker, derived from SolidCraft's discovery patterns. State exposes candidate ID/name/presence only; no paths, credentials, version probes, process launch, automatic scan or grant. Qualification uses fake candidates and real Linux pointer controls. Actual ACP process transport, chat, source grants and Windows UI remain separate.

## Source licensing (#80)

Original Remote source: MIT, root LICENSE and Cargo SPDX metadata. Retain NOTICE.md and LICENSES/ for upstream adaptations; new preview packaging includes them. Embedded runtime, Forge and dependencies retain their own licenses. A full binary redistribution inventory is still outstanding.

## Parent communication snapshots (#66)

Per-operation worker retains the existing bounded redacted trace. A nonblocking shared snapshot feeds the GUI while busy; final trace is authoritative. Linux delayed plugin stdio peer and actual GUI 47104716894 proved a request appears before completion. No native staging or Python live output claim. Follow-up retains transport/endpoint identities, actual wire frames and loss markers without credentials.

## External MCP client templates (#87)

Existing authenticated loopback listener only. Codex TOML and Claude Code JSON templates refer to FORGE_REMOTE_MCP_TOKEN, copied separately on explicit local click. The generic connection-details copy remains. No client configuration writes, process launch, new grants or secret in templates/control state. Existing real HTTP/GUI suite verifies copy operations and authorization. ACP Assistant is optional and uses no second CAD or MCP stack.

## Parameter metadata (#85)

The full native display snapshot is read within the verified post-publication token bracket. The existing user-only Draft and worker verification remain independent. Metadata parsing is bounded and fail-closed; absence falls back to the old numeric draft. No new mutation authority.

## Assistant dynamic configuration (#93)

Modern ACP configOptions are session-owned authoritative data. Pending selection is not optimistic; exact correlated response settles it, including dependent choices. Unsupported choices refused, prompt blocked during update, ordinary remote rejection retains confirmed data; auth/protocol failure disconnects. Fixed fixture only, no real provider or GUI yet.

## Structured communication (#89)

One bounded ring owns both typed parent-request rows and legacy text; the final ring is authoritative. Session IDs are operation-local. Worker staging summary is buffered and imported as notes, not asserted as parent wire events. No raw payloads or credentials; explicit loss counter. UI gate observes delayed actual peer TX then correlated result.

## Assistant picker (#91)

Discovery keeps local executable paths for local profile prefill only. Control state contains IDs/presence and profile count, never paths, names of user profiles or arguments. In-memory profiles are inert; no process spawn or API key storage. Actual GUI acceptance before merge.

## Assistant file references (#95)

Explicit owner-selected local paths only. Bounded session draft, removable before send; attachment-only messages supported. Paths encoded as JSON data in ACP text, not file contents, grants or shell syntax. No file read/import; no cross-session retention. UI picker and endpoint content adapters are separate.

### ForgeScript model domain (#119)

Workspace is the sole source owner. Model IDs and document-local revisions, not active view or native document IDs, identify ForgeScript source. Execution keeps bounded source-run history keyed by model/revision; CAD Work/Reply remains the existing asynchronous path. Model MCP access is separately granted at Connect: the then-current model and session-created models only, with revision-aware updates. The model grant is independent of later GUI selection. Do not treat it as execution authority or a filesystem sandbox. Model tools: model_list/create/read/update and run_list/read/parameters/measure; no raw engine calls. run_parameters returns a bounded immutable projection of the verified native publication table, not a live active-document read. run_measure returns bounded body measurements captured under the same native publication identity/revision check; it never exposes native selectors or re-queries a different active document. A creation request_id is unique within the grant; replay retrieves its result, never creates a duplicate. Run history is memory-only (32 entries), output bounded, no geometry inspection in this slice. Native run/inspection authorization still needs separate qualification.

## Agreed runtime target

All ForgeModel source runs, whether authored locally or via Assistant, will use the same shared RustPython/Forge WASM guest and Wasmtime host in Remote. The SolidCraft plugin uses a WIT adapter to the same runtime contract. Keep the existing CAD worker and model/run controller; the host adapter owns the backend, scoped transactions and publication. Native Python is temporary and trusted-only until that migration is qualified. No second agent runtime, no native fallback for AI source, and no claim that the current preview implements WASM.

## Assistant default CAD connection (#127)
Connect requests the existing session-scoped model grant, automatically; advanced read-only/chat-only are distinct actions. Host scope and revocation remain unchanged. The system prompt is sent only if advertised in ACP sessionCapabilities; otherwise the first real user prompt has a separate context text block. It contains no token or model source. No extra inference turn. HTTP MCP transport retained for this slice; actual Codex discovery is a separate acceptance requirement, not established by handshake alone.

ACP tool_call/tool_call_update are merged by toolCallId within the current turn, preserving omitted fields. The 256 retained-entry bound counts distinct activities/text entries, not repeated deltas; the existing transport quotas count every frame. Regression fixture sends 300 sparse deltas and verifies completion and a second prompt on Linux and Windows.

ACP reader uses bounded backpressure on its 128-frame queue, with existing total frame/byte quotas, a per-enqueue deadline and forced-shutdown cancellation. Fixed staging exchanges retain fail-fast queue behavior. Tool notifications are not dropped during a successful session.

Assistant presentation (#128 first slice): transcript renderer is separate from the ACP worker and accepts immutable snapshots only. Turn timestamps are monotonic, conversation scrolls above a bottom panel, and layout tests expose only rectangles. Fenced code formatting is display-only, no HTML or interactive links. Docking is implemented; persistent window placement follows independently.

Session tool discovery/use indicators are monotonic within the active Assistant grant and reset on revoke. They observe completed owner catalogue/tool operations, not agent text. Existing external grants and historical activity cannot set them. UI screenshots contain only synthetic fixture data and no credentials.

The reference adapter (#132) embeds the exact qualified upstream modeling.json and a small provenance record, validates the Git blob and frozen Forge runtime identity at build preparation, and exposes bounded category and exact operation lookup through the existing model grant. No duplicate API registry, runtime network or arbitrary path. Expected IR and execution evidence stay outside the lookup response. A bare ambiguous method name returns candidate operation IDs. A local build without tracked identity identifies the snapshot as snapshot_only; a mismatch withholds data. Refresh the upstream artifact and identity atomically with the runtime pin. Forge-owned skill generation and static/runtime validation remain separate.

Document workbench (#128): the root viewport owns Workspace, Execution, source tabs and diagnostics. The Assistant uses one Setup/Chat and a two-state Docked/Native placement, default Docked. Native placement uses an immediate OS viewport with the same owner thread and shared panel body. No model or chat state is copied; closing the Assistant disconnects and revokes access, never closes the document. UI controls carry viewport-local geometry and a viewport tag for native controls. The Linux GUI suite verifies distinct columns and exercises an actual connected native viewport; the independent Win32 and X11 smoke tests prove window movement, resizing and close isolation without an agent. The real Windows provider session, multi-monitor placement and disk persistence remain separate acceptance.
