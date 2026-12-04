# Developer handoff

Updated 2026-12-04. Read [design](design.md), [plan](plan.md), [AGENTS.md](../AGENTS.md) and the applicable issue/change. Current status only; [log](log.md) and numbered changes preserve historical evidence.

## Qualified baseline

- `main` developer preview c63b1fcf (#207), same source tree qualified by 47344523481. `dev` f942bcad (#164) integrated default assistant-preview passed Linux and Windows 47365576885. [Windows portable preview](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47365576885/artifacts/15855724537); manual Windows/provider/multi-monitor acceptance remains open. No release or tag.
- Current pin c8a7b0ddb169c85d9a92737101f045a018533f99 (Forge DEV Step0077 equivalent legacy source), app 0.1.0, Rust 1.99.1, SolidCraft 0.54.1. Consolidated Runtime #203, revision-bound Runs #209, shared publication #212, run comparison #215, opt-in linked validation #164 all integrated. Linked validation 11 serial and six actual no-sibling cases passed 47341040868; default process worker is still selected. #157 owns resource/containment comparison and final packaging decision.
- Trusted-local Native Run only; no AI-origin Run or production general WASM execution. Validation checks syntax/IR, not CAD. Portable checksums qualified; distribution license (Forge DEV upstream #359) unresolved.

## Active gates and next actions

1. #210/#213: immutable root S85 source c3458f13, Runtime main 047b3cb8, exact modeling/manifest blobs (112 operations/9 geometry types). Both actual generated locks audited. Old 13 real WASM/CAD cases passed 47361889308. Combined linked cross-platform 47364568745: Windows passed, Linux ACP fixture timed out because it hardcoded S77/105/four move candidates. Corrected exact reference expectations from pinned contract; rerun 47366910156. After actual linked and default combined preview acceptance, restore fast and merge. Do not silently repin.
2. #217/#218: real named WASM/CAD private stage reuses bounded Session and shared NamedCommand/NamedTransaction; exact reviewed manifest and live version/selected schemas, actual Box/Sphere/mixed, independent reopen and discard/denial. Draft gate 47365731919. No publication or new permission. Integrate after #213. Then define exact source and desktop binding permit before common execution reaches product.
3. #219/#220: human-facing searchable Forge API reference (Help), same version-bound contract as Assistant. Actual UI/consumer qualification 47366569062; reconcile with S85 as needed. Continue parallel product increments, not only infrastructure.
4. Promote coherent qualified dev milestone to main via merge commit; no release without explicit approval. Retain latest qualified Windows artifacts for manual testing. #157 remains open for single-executable packaging, memory and native crash containment.

## Guardrails

Default `build.yml` selects fast; CI policy and pins live in `ci.yml`. Never lower tests to get green. Keep actual CAD geometry/reopen evidence distinct from fake peers and validation. Preserve model IDs, revision/dirty guards, local run confirmation, permission scope, staged rollback and no native fallback for untrusted source. Keep third-party notices and exact lock. Do not modify the Runtime repository during Remote-only cleanup.
