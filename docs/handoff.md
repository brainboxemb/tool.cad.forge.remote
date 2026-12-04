# Developer handoff

Updated 2026-12-04. Read [design](design.md), [plan](plan.md), [AGENTS.md](../AGENTS.md) and the applicable issue/change. Current status only; [log](log.md) and numbered changes preserve historical evidence.

## Current baseline

- `dev` leads; `main` is a minimal MIT landing branch, not yet a qualified product release. Short-lived issue branches squash into dev. No release authorized.
- Cargo app 0.1.0; Rust 1.99.1; SolidCraft 0.54.1; Runtime pinned to `d2d26fec4284ad60c4674bd5ce4b448c6ae57b93`, Forge DEV Step0077. No pin change in #179 infrastructure.
- Root resolver-3 Cargo workspace #188 merged at `58187d72`: Linux/Windows assistant-preview 47330966261, actual WASM/CAD 47332869026 (12 positive/negative cases and expected symbolic-source unsupported observation), reconciled fast 47336015267 green. Product and test-only locks, CI policy and Rust toolchain unchanged. Separate integrated dev 47336222410 in flight at recording.
- #190 immutable source inventory, #192 dependency-license inventory and #194 shared CI/cache policy merged. All three common workflow/action files byte-identical with Runtime dev. #195 narrative push 47330790464 and integrated 47330168468 green (Windows exact retry). See [change 0193](changes/0193-standard-cache-scheduling.md).
- Current app retains trusted-local Native Run only, real private staging/reopen, document-first editor and one scoped Assistant. Separate validation worker provides isolated syntax and IR checks, not CAD. No AI-origin Run or production general WASM execution.
- Latest completed integrated dev preview at recording: [47330168468](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47330168468), [Windows portable artifact](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47330168468/artifacts/15839970602). Manual Windows/provider/multi-monitor acceptance and Forge DEV distribution license (UNKNOWN, upstream #359) remain open.

## Next actions (in order)

1. Let integrated workspace dev 47336222410 finish rather than cancel it with another code merge. #199 fixture-only Windows readiness correction reconciled head `67f154f4`: actual mcp-cross 47332212542, initial fast 47332990285 and reconciled fast 47336275428 green. Merge after prior dev gate finishes. #197 checksum candidate reconciled head `55fd925d`: full actual assistant-preview 47336528021 running; integrate after qualification, reconcile #199/index and restore fast. No change to production timeouts.
2. Compare actual post-workspace cache hits, per-command compile and job time on subsequent dev/PR builds. Cache keys include manifest/locks and GitHub cache scope; PR-only cache is not shared with sibling PRs. Keep ordinary Cargo and trusted dev cache seeding, no custom cache or relaxed trust policy.
3. Runtime main `c8a7b0dd` contains consolidated workspace and independently qualified host Git dependency (Runtime #100, 47325333944, Linux/Windows, no CAD/native interpreter). Runtime dev still has active qualification. Rebuild stale #164 against an approved immutable qualified interface, not its old nested path/lock. Direct Git consumption with the native interpreter feature is explicitly not qualified because of checkout-local frozen source input. Separate guest preparation/identity schema 2 from host Cargo resolution; preserve same Forge source identity, actual worker/native/harness acceptance and all permission boundaries until replacement. Do not silently change the dev pin or adopt a second production execution engine.
4. Keep #154/#156 staging fixtures and #117 temporary trace draft as historical candidates; use their actual geometry/reopen assertions for generic host capability and staged rollback, not model-specific production modes. No removal of worker/default changes without linked acceptance and resource/failure containment comparison.
5. Produce exact integrated Linux/Windows preview, then stable main promotion as a source milestone; manual acceptance and release are separate.

## Guardrails

Default `build.yml` selects fast; CI policy and pins live in `ci.yml`. Never lower tests to get green. Keep actual CAD geometry/reopen evidence distinct from fake peers and validation. Preserve model IDs, revision/dirty guards, local run confirmation, permission scope, staged rollback and no native fallback for untrusted source. Keep third-party notices and exact lock. Do not modify the Runtime repository during Remote-only cleanup.
