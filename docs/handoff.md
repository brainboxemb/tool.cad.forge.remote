# Developer handoff

Updated 2026-12-04. Read [design](design.md), [plan](plan.md), [AGENTS.md](../AGENTS.md) and applicable changes. Historical evidence belongs in [log](log.md) and [change records](change-index.md).

## Integrated baseline

- main 0cafd02 (#233): Step0085 developer preview, Linux/Windows promotion gate 47379410599 passed. [Windows preview](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47379410599). Manual Windows/provider/multi-monitor acceptance remains open; no release or tag.
- dev 16b6c0c (#227): owner-authorized experimental named WASM publication, actual 47377306963 and final fast 47379587198 passed. Current Runtime pin 047b3cb82f7ed2468fb508ceacf670e257d87153, Forge DEV S85 c3458f1360f5f3eaba64eef70535c8489f975e6c, 112 operations/9 geometry types, SolidCraft 0.54.1. No lock change.
- Default Native Run remains trusted-local only; validation worker unchanged. No AI-origin Run grant or distribution license resolution (Forge DEV #359).

## Active integration and next actions

1. #231/#232: actual experimental Linux WASM editor Run passed 47381060843, including unchanged prior private and owner gates, asynchronous Job and mandatory real X11 local-box/remote-denied/unsupported/recovery. Reconcile identical #227 squash tree; restore fast and qualify final PR, then integrated default preview. Named Box/Sphere subset only; no WASM parameters, Windows packaging or Assistant execution.
2. #224/#225: actual Linux/Windows validation cross 47374727521 (Windows exact retry) and final fast 47379705610 passed. Reconcile current dev; integrate separately.
3. #222/#223: paired and linked actual validation measurements 47373943702/47371423719, final fast 47378068705. #228/#230 controlled same-guest/same-runner comparison 47377050902 and final fast 47381215263 passed; reconcile parent and dev. Keep default validation worker, no containment claim or packaging decision (#157).
4. Continue experimental WASM parameter and model capability expansion with actual geometry, then Windows preview. No native fallback or new grants; keep manual acceptance distinct.

## Guardrails

Default build.yml fast; ci.yml owns policy and pins. Preserve source/desktop identity, permission, deadline, rollback, exact lock and actual geometry gates. Do not treat stubs or cached evidence as geometry. No release without approval.
