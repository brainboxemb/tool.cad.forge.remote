# Developer handoff

Updated 2026-12-04. Read [design](design.md), [plan](plan.md), [AGENTS.md](../AGENTS.md) and the applicable issue/change. Current status only; [log](log.md) and numbered changes preserve historical evidence.

## Current baseline

- `main` is now the qualified developer-preview source milestone `c63b1fcf` (#207), with the exact source tree qualified by Linux/Windows run 47344523481. Initial divergent landing history was reconciled in an ancestry-only dev merge, without altering the qualified tree. Dev leads; normal squash integration and merge-commit promotion continue. No release/tag or manual acceptance.
- Consolidated Runtime #203 integrated into dev `6d73cfc7`; pin `c8a7b0ddb169c85d9a92737101f045a018533f99`, Forge DEV Step0077 equivalent legacy source, Cargo app 0.1.0, Rust 1.99.1, SolidCraft 0.54.1. Cross-platform candidate 47339461226, license metadata 47339713522, corrected actual WASM CAD 47344567821 and final fast 47346692613 passed. Integrated dev preview 47347585958 pending at recording. Product lock unchanged; ordinary Git host in test-only lock. No generic CAD execution grant.
- Current production behavior remains trusted-local Native Run only, real private staging/reopen, document-first editor and one scoped Assistant. Separate validation worker provides isolated syntax and IR checks, not CAD. No AI-origin Run or production general WASM execution. Portable checksums qualified; manual Windows/provider/multi-monitor acceptance and Forge DEV distribution license (UNKNOWN, upstream #359) remain open.

## Next actions (in order)

1. Application increment #208/#209: revision-bound Runs tab and verified historical measurements/parameters, borrowed headless projection, no duplicate state or backend mutation. Linux/Windows candidate 47345578816 passed; actual desktop evidence shows retained 30,780 mm³ vs live 56,980 mm³, older revision and failed-run unavailability. [Windows candidate](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47345578816/artifacts/15848570272). Reconciled with #203, final fast 47347688880 passed before this handoff refresh. Integrate once exact dev gates permit.
2. #211/#212: shared host-owned staged publication extracted from native interpreter; Linux/Windows consumer 47346367309 passed, reconciled fast 47348412035 passed. Integrate with #209 without overwriting shared module declarations/docs. This is structure for real shared execution, not new authorization.
3. #163/#164: linked library candidate 47341040868 passed both OS (11 serial and 6 app acceptance); reconciled with merged #203, fast 47347906341 passed. Preserve default worker and containment until linked default/real consumer qualification and resource/failure comparison. Do not mix pending changes into an in-flight integrated dev gate.
4. #210: Forge DEV root-layout snapshots. Runtime #111/#112/#113 independently qualified exact archived S77 and S85; Runtime integrated dev af8842211 passed 47345986080, main still legacy at recording. S85 generated modeling artifact has 112 operations/9 geometry types and its build source tree exactly equals archive snapshot c3458f13. Record original build source and archive identity separately; adopt coordinated qualified Runtime main pin and matching API reference together. No moving branch pin or step-prefixed source path.
5. Next functional milestone: common named capability/transaction with actual CAD reopen/rollback and permission checks, using shared host publication. Continue editor/Assistant features (#119/#134) in bounded increments. Retain prior real geometry assertions, not model-specific production modes. Promote coherent qualified dev milestones to main regularly; no release without explicit approval.

## Guardrails

Default `build.yml` selects fast; CI policy and pins live in `ci.yml`. Never lower tests to get green. Keep actual CAD geometry/reopen evidence distinct from fake peers and validation. Preserve model IDs, revision/dirty guards, local run confirmation, permission scope, staged rollback and no native fallback for untrusted source. Keep third-party notices and exact lock. Do not modify the Runtime repository during Remote-only cleanup.
