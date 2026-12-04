# Developer handoff

Updated 2026-12-05. Read [design](design.md), [plan](plan.md), [AGENTS.md](../AGENTS.md) and applicable changes. Historical evidence belongs in [log](log.md) and [change records](change-index.md).

## Integrated baseline

- main 0cafd02 (#233): Step0085 developer preview, Linux/Windows promotion gate 47379410599 passed. Manual Windows/provider/multi-monitor acceptance remains open; no release or tag.
- dev 9d355e85 (#249): integrated Windows private native staging, bounded host-only save deadline (#246), actual Linux/Windows gate 47445726910 (152/151 core, 5/6 actual cases). Public Runtime #238 and authored Simple Box #243 with read-only local editor observation passed 47442519982. Exact Runtime 24351490284465c5debe08dcd7ea4c0eaf1f14c3, Forge S85 c3458f1360f5f3eaba64eef70535c8489f975e6c, 112 operations/9 geometry types, SolidCraft 0.54.1. No default Run switch, AI-origin Run grant or distribution license resolution (Forge DEV #359). Keep default paired validation worker (#157).

## Active integration and next actions

1. #248: authored CSG private gate 47442357447 passed five cases. Combined real local editor gate 47445839906 failed on the retained measurement name assertion (native name versus normalized body_id); correction retained, exact combined gate required. Reconciled merged #249 without changing its staging code or lock. Keep all geometry/owner/refusal checks.
2. #251: Windows private gate 47446169807 passed all 18 generic/Box/CSG cases (artifact 15900617713); Linux failed obsolete retained native-name assertion. Reconciled candidate includes corrected #248 and actual #249 evidence; full cross gate required. #252: actual Windows local editor and owner publication. #253: separate evidence-bound Windows WASM portable preview. Integrate in that order; no new model feature PRs until the current candidates are resolved.
3. Backlog cleanup: closed #117 (native trace proposal parked in #116), #154 (historical typed-mode evidence and residual regression review in #153), #156 (independent countersink analytic fixture retained for #155). All branches, commits and CI evidence preserved; underlying issues remain open. After Windows preview, parameter edits #26, wider catalog including #155, HUB75 models.

## Guardrails

Aim for at most five open PRs, one active implementation and one coordinated test integration candidate besides necessary existing dependencies. Future proposals belong in issues. Close superseded/finished experiments with evidence, not their underlying unresolved issues. Default build.yml fast; ci.yml owns policy and pins. Preserve source/desktop identity, permission, deadline, rollback, exact lock and actual geometry gates. No cached/stub geometry claims or native fallback. No release without approval.
