# Modular application and shared runtime integration (#157)

Status: proposal, not a production change. Runtime companion: brainboxemb/lib.rs.cad.forge.runtime#73.

## Maintainer direction

Use normal modules and libraries, individually testable. Prefer one
user-facing Remote executable. A DLL or separate process is not required
merely to separate functionality or avoid blocking the editor. Do not
ship additional programs simply to avoid a dependency/lock change.
Preserve the agreed common WASM execution architecture for user and
Assistant source and the shared runtime used by the SolidCraft plugin.

## Current implementation audit

- src/lib.rs already exports headless application modules, including
  Workspace, ForgeModel, execution, validation, Assistant and MCP.
  Fast CI already excludes egui, RustPython and SolidCraft.
- src/main.rs is about 1,077 lines on the inspected dev snapshot. Editor
  contains application state, orchestration, event-loop and presentation
  responsibilities. Parameter, communication, validation and Assistant
  UI already have dedicated modules; reuse rather than replace them.
- src/validation.rs already implements a revision-bound, debounced
  asynchronous ValidationService with an injected FnMut backend.
  It never executes Python/CAD and is independently unit-tested.
- src/validation_worker.rs adds a supervised fixed sibling executable,
  stdio JSON protocol, identity handshake, recycling and bounds.
  Runtime #59 explicitly chose this packaging to avoid changing the
  consumer lock. Its SourceValidator library interface already exists.
- src/execution.rs defines Backend, Work, Reply and Execution. Its
  unit tests inject backends. src/native.rs currently mixes trusted
  native runtime, staging CAD transport, child supervision, save,
  publication and parameter-edit operations.
- src/forge_run.rs owns run history and snapshots but imports BuildOutput
  from execution; consider moving shared result types to a neutral model
  contract module if it removes a real dependency cycle.
- src/assistant.rs and its submodules implement session/protocol state;
  MCP owner and UI adapters are separate to a degree. Preserve the existing
  view-independent model API and revision/authorization semantics.
- ci.yml has independent fast, UI, MCP, validation and geometry profiles,
  but packaged validation is built separately and depends on a pinned
  Runtime experimental crate. Improve boundaries rather than multiply
  build profiles indiscriminately.

## Target dependency direction

```text
forge-cad-remote.exe (composition root)
  ├─ Editor / document UI / Problems
  ├─ Assistant UI
  ├─ Incoming MCP / local control adapters
  └─ application services
      ├─ document workspace + model contracts
      ├─ Assistant session + scoped model access
      ├─ validation scheduler + run controller
      └─ injected runtime and CAD ports
          ├─ shared Forge Runtime library
          │   └─ bounded Wasmtime guest (RustPython + Forge)
          └─ SolidCraft adapter
              ├─ transport
              ├─ private CAD transaction
              └─ verify / publish
```

This is a logical dependency graph, not a request for a separate Cargo crate
per module. Core must not depend on egui, Wasmtime, a provider login, a CAD
process or a filesystem path. Presentation translates user events into
application commands and reads state; it does not own model/permission
semantics. Assistant and UI share the same Workspace, validation and run
services. Do not create a second model store or CAD engine.

Prefer a statically linked shared Rust runtime library; use DLL only if an
explicit distribution or ABI requirement justifies it. Reuse the existing
ValidationService injection point with a library adapter. Initialize
expensive Wasmtime compilation off the UI owner thread, preserve fresh
bounded guest stores, no CAD during syntax/model validation and no
native fallback for untrusted source. Keep model origin/revision/grant
checks independent of the runtime adapter.

WASM isolates guest capabilities but does not isolate a native engine
crash, abort or host-level memory exhaustion. Measure the failure and
resource containment requirements. If process isolation is justified,
compare a private worker mode of the same executable (as the existing
trusted native worker does) with in-process library invocation. A DLL
does not add process isolation. Do not remove protection solely to
reduce file count. Existing two-file preview remains intact until
the selected replacement passes qualification.

## Independently testable modules and gates

| Boundary | Test without | Representative acceptance |
| --- | --- | --- |
| Document/model workspace | UI, runtime, CAD | Model identity, revisions, dirty state, independent tabs, no stale updates |
| Assistant session/model access | actual provider, CAD, UI | Scripted ACP/MCP peer, session grants, cancellation, scoped models and revision checks |
| Validation scheduler | actual WASM, GUI, CAD | Injected validator, debounce, stale results, disconnected worker, diagnostics bounds |
| Runtime library | Remote UI, Assistant, CAD | Existing exact syntax/IR cases, resource and isolation negatives, recovery, version identity |
| Execution orchestration | CAD, GUI | Fake Backend, run-state transitions, cancellation, history and publication refusal |
| SolidCraft transport | Forge VM, GUI | Scripted subprocess/transport, deadline, quota, failure latch and cleanup |
| CAD adapter / staging | GUI, actual Assistant | Real CLI, independent geometry and reopened results, parameter and transaction evidence |
| Presentation | real provider / CAD where not relevant | Layout, controls, document/Assistant state; actual provider/manual acceptance separately |
| Portable integration | none of required production components | Same exact dependency identity; full original Linux/Windows acceptance and package checks |

Reuse existing tests and profiles first. In a single configured CI job,
compile shared targets once, use normal targeted Rust module tests
(e.g. cargo test --locked --no-default-features --lib validation::tests)
for iteration, and retain full required acceptance for integration.
Do not declare stub/filtered tests to be real CAD acceptance.
Measure compile/startup time, peak memory, artifact size and CI wall
time before/after; do not make unsupported savings claims.

## Migration order

1. Review Runtime #73 and extract reusable Wasmtime library surface
   while preserving existing worker and all current tests.
2. Integrate library behind existing ValidationService and qualify it
   separately from UI and CAD. Explicitly reconcile Cargo.lock, guest
   build identity and resource policy. No changes to authoring or run
   permissions.
3. Compare containment alternatives and qualify selected integration
   in Linux/Windows; remove standalone worker packaging, IPC, cache
   and handshake only if equivalent required checks remain. Keep
   exact identity checks for the embedded guest and runtime.
4. Refactor Editor composition in small behavior-preserving slices:
   move document actions, validation coordination and run handling
   behind application services; keep thin UI. Split existing native
   adapter along transport/transaction/publication boundaries only
   as justified by actual dependencies. Avoid wholesale renaming.
5. Connect generic WASM execution from Runtime #73 to the same run
   controller, with the same CAD adapter and no native fallback for
   untrusted models. Retain all independent geometry/rollback gates.
   Retire the temporary trusted native execution route only after
   full WASM acceptance.

No new execution grants, consumer pins, dependency changes or removal
of executables are authorized by this design-only PR. The current native
preview and existing qualification evidence remain unchanged.

## 2026-12-07 — Finish the agreed one-executable migration

Maintainer reaffirmed the architecture after the S117 integrated preview doubled from 28.93 MB (initial Windows ZIP) to 60.97 MB (S117). Existing #164 linked adapter and #228 same-guest comparison are the implementation baseline; do not redesign the scheduler. #228 measured 158781448 linked vs 151426912 paired executable bytes in the earlier S85 feature graph, so no claimed saving before measuring the current integrated product. Both S117 validation and execution guest binaries are about 30.5 MB uncompressed. The current pinned zero-import SourceValidator accepts a strict nine-export project ABI with no CAD import; the execution guest has forge_stage.call and a separate run ABI. Do not feed execution bytes to the existing validator or loosen its import checks. First migration: both existing Assistant/integrated profile pairs use the linked adapter, no worker build or package; default fast unchanged after qualification, no new profiles, same Cargo locks and S117 pin. Retain the old paired adapter only in explicitly selected legacy diagnostic profiles until cleanup. Packaging requires a fresh validation guest manifest, exact lock and guest bytes, actual linked self-test in a fresh directory without a sibling, exact tested app hash and complete ten cases; no paired fallback. Preserve all 24 native, 44 private WASM CAD, nine owner/publication, nine real editor and Assistant platform gates. Extend linked project tests to preserve semantic, diagnostic, resource and recovery coverage; former stdio-frame tests remain diagnostic of the legacy protocol, not a required production IPC. Validate runs off the UI owner with fresh stores, fuel/memory/epoch bounds, zero host imports. An in-process native engine abort is not separately contained; no claim of equivalent native crash containment. User prefers ordinary library integration; retain explicit known limitation rather than adding a second executable without evidence. This slice does not unify the two distinct guest modules or remove native CAD execution. Upstream Runtime owns the unified guest/host ABI and requires explicit capability denial in validation mode. Retire trusted native route only after its full CAD/parameter/rollback qualification can be replaced. No public release or repin. Compare actual packaged sizes and build times with S117; all gates must pass before integrating.

First draft run 47880579326 failed in the inexpensive build-plan gate before compilation: load_config still explicitly prohibited linked validation in any desktop/package profile. Update the actual plan guard and its existing regression expectations, not merely the graph resolver: require exactly one linked application build and preceding linked acceptance before packaging; paired worker is now limited to its isolated diagnostic profile, mixed/late/missing linked acceptance is rejected. No compilation or qualification claim from that run.


## Windows integrated qualification 47881658457

Linux archive 16087958009 verified independently: 59 file hashes, 24 native, 44 private WASM CAD, 9 publication, 9 editor, 52 Assistant, 10 validation cases, both distinct embedded guest hashes, no worker executable, consecutive exact document bindings. ZIP 69,120,575 bytes (5,710,364 smaller than paired S117 Linux). Windows evidence 16089124041: native, linked validation (10/10), Assistant, 44 private CAD, all 9 publication witnesses passed; first actual local editor Run failed with private stage Timeout after about 22 seconds. No Windows archive and no merge. Windows linked executable is 182,917,120 bytes versus paired 152,292,864 + 45,112,832 bytes; linked guest preparation 33.64 s versus previous worker 610.39 s (different cache state; not a controlled benchmark). Failure screenshot confirms syntax valid and disconnected after failed Run. Existing evidence does not distinguish stage handshake, save, reopen or other timeout; concurrent compilation pressure is only a hypothesis. Add bounded phase and request timing to the existing Communication trace and retain it on fixture failure; no deadline, resource, authorization, geometry or test changes. Requalify exact binary. The one-module migration remains upstream #182/#183; do not introduce a second scheduler or assume a retry proves a fix.


## Qualified linked preview 47889148792

Exact head `1a584814b2f969a32a92fe5fd992312904a92e8c`, synthetic merge `c15bcc4ae302d3996f6ea8f4387479b9bd99385f`, Linux and Windows all selected gates passed. Exact Windows ZIP artifact 16091453978, 56,084,455 bytes, SHA-256 `e4aa45bd0f5915b082aff0785c69a982992db23e7b81a7f6fcfb3baee2112d70`; Linux 16093055044, 69,118,129 bytes, SHA-256 `1f6ba2885b97c6b4b7a680bbead25d05128d13668a4d8f554dcba8c5d83ed98e`. Independently checked complete 59-file checksums in both packages, exact binary identity, native/Assistant/validation/WASM/editor/publication results and absence of worker executable. Windows 182,920,704-byte binary, 10 linked application acceptance cases, 24 native, 44 private, 9 publication, 9 editor, 6 Assistant. Linux 52 Assistant cases. Earlier Windows timeout not reproduced; diagnostics are not a proven fix. Windows guest preparation 26.282 s, runtime unit 275.109 s, full CAD gate 688.219 s; these measurements are cache/runner dependent. No increased timeouts or reduced tests. Retain the exact archives for manual acceptance. Restore fast. #280 remains separate: no second guest removal yet and no native route retirement or public release.
