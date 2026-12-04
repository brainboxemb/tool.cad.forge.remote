# Developer handoff

Updated 2026-12-04. Read [design](design.md), [plan](plan.md), [AGENTS.md](../AGENTS.md) and the applicable issue/change. Current status only; [log](log.md) and numbered changes preserve historical evidence.

## Integrated baseline and qualification

- `main` developer preview c63b1fcf (#207), same source tree qualified by 47344523481. `dev` 3844fe11 (#213), reconciled S85 and API reference browser: linked 47366910156, combined assistant-preview Linux/Windows 47371253404 and final fast 47373886002 passed; integrated dev qualification 47374310087 was still running when recorded. [Qualified candidate Windows portable preview](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47371253404/artifacts/15859497533). Manual Windows/provider/multi-monitor acceptance remains open. No release or tag.
- Current pin 047b3cb82f7ed2468fb508ceacf670e257d87153 (Forge DEV immutable root S85 c3458f1360f5f3eaba64eef70535c8489f975e6c), exact modeling/manifest and generated locks, 112 operations/9 geometry types. Old 13 actual WASM/CAD cases passed 47361889308. Consolidated Runtime #203, revision-bound Runs #209, shared publication #212, run comparison #215, opt-in linked validation #164, human API reference #220 and S85 #213 integrated.
- Trusted-local Native Run only; no AI-origin Run or production general WASM execution. Validation checks syntax/IR, not CAD. Default validation worker remains selected; distribution license (Forge DEV upstream #359) unresolved.

## Active gates and next actions

1. #217/#218: real named WASM/CAD private stage reuses bounded Session and shared NamedCommand/NamedTransaction; actual 11-case gate 47367528626 passed, S85-reconciled final fast 47374533672 passed. Integrate after exact S85 integrated qualification. No publication or new permission.
2. #224/#225: Problems source navigation with exact model/workspace revision and Unicode-aware line selection; no source mutation. Actual Linux/Windows validation cross 47372761317 passed on previous pin, S85-reconciled 47374727521 pending at recording. Restore fast and integrate after qualification on current dev.
3. #226/#227: experimental move-only stage request and existing Run owner authorization, independently reopened stage bytes, recheck desktop identity/revision and permission/deadline before separate-tab publication. No production mode or new AI permission. Core and stub checks passed; old actual headless stage tests timed out on 47374216826 before new desktop tests. Serialized those tests without weakening expectations; retry 47375444590 pending at recording. Require actual desktop publication/denial evidence before integration; reconcile with #218.
4. #222/#223: actual paired and linked Linux/Windows acceptance passed, measurements 47373943702 and 47371423719; same S77 pin but different guest bytes, so results are observations, not controlled comparison. S85-reconciled fast 47375242542 passed. #228 owns same guest/same runner controlled measurement; #157 remains open for single-executable packaging and native crash containment. Do not select default yet.
5. Promote coherent qualified dev milestone to main via merge commit; no release without explicit approval. Continue parallel product increments, not only infrastructure.

## Guardrails

Default `build.yml` selects fast; CI policy and pins live in `ci.yml`. Never lower tests to get green. Keep actual CAD geometry/reopen evidence distinct from fake peers and validation. Preserve model IDs, revision/dirty guards, local run confirmation, permission scope, staged rollback and no native fallback for untrusted source. Keep third-party notices and exact lock. Do not modify the Runtime repository during Remote-only cleanup.
