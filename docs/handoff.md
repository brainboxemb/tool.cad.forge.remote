# Developer handoff

Updated 2026-12-04. Read [design](design.md), [plan](plan.md), [AGENTS.md](../AGENTS.md) and applicable changes. Historical evidence belongs in [log](log.md) and [change records](change-index.md).

## Integrated baseline

- main 0cafd02 (#233): Step0085 developer preview, Linux/Windows promotion gate 47379410599 passed. Manual Windows/provider/multi-monitor acceptance remains open; no release or tag.
- dev 7b3bbd3b (#225): qualified experimental Linux editor WASM Run (#232), RSS observation (#223), Problems navigation (#225). Integrated #232 preview 47388354365 and #223 preview 47389823198 passed Linux/Windows; #225 actual validation-cross 47388632871 and final fast 47389972191 passed. Regular Windows preview artifact 15870505673 (run 47388354365); no WASM Run in portable preview.
- Current Runtime pin 047b3cb82f7ed2468fb508ceacf670e257d87153, Forge DEV S85 c3458f1360f5f3eaba64eef70535c8489f975e6c, 112 operations/9 geometry types, SolidCraft 0.54.1. Default Native Run remains trusted-local only; validation worker unchanged. No AI-origin Run grant or distribution license resolution (Forge DEV #359).

## Active integration and next actions

1. #234/#235: consumer-owned admission first slice actual CAD/editor 47389770213 passed (artifact 15871150757); reconcile independent changes, restore fast and integrate. Then switch experimental editor to public Runtime::load/info/run using exact qualified host/guest and audited locks. Runtime 24351490 exact main execution/payload 47389575738 passed Linux/Windows; preserve default request limit, no automatic expansion. No per-shape runtime modes.
2. #228/#230 controlled same-guest comparison 47377050902 passed; reconciled fast 47390114578 passed, integrate after current dev reconciliation. Keep default validation worker pending #157; no containment claim.
3. Actual catalog Simple Box with parameters, then CSG Cube, broader models and Windows WASM qualification. Preserve all earlier real cases, permission and owner checks. No native fallback.

## Guardrails

Default build.yml fast; ci.yml owns policy and pins. Preserve source/desktop identity, permission, deadline, rollback, exact lock and actual geometry gates. Do not treat stubs or cached evidence as geometry. No release without approval.
