# Fast gate measurement and documentation discovery (#173)

Refs #165. The controller used unittest discovery pattern test_build_*.py, but the documentation checks were named test_documentation.py. Previous successful fast gates did not execute those four tests; rename into the actual inventory and qualify them, fixing actual failures rather than ignoring them. Add safe subprocess durations to the existing action report and CI job summary. Retain all original action, feature, geometry, provider/GUI and platform gates, no runtime checkout/pin or lock change. No new build profile.

## Measured pre-change reference (2026-12-04)

These are GitHub job wall times from actual completed jobs (excluding scheduling/other jobs), not guaranteed development latency:

| Run | Profile | Linux verify | Windows qualify |
| --- | --- | ---: | ---: |
| [47307494423](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47307494423) | fast | 28 s | — |
| [47308537594](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47308537594) | fast | 30 s | — |
| [47309715555](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47309715555) | fast | 50 s | — |
| [47309082054](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47309082054) | mcp-ui | 159 s | — |
| [47309382035](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47309382035) | mcp-ui | 219 s | — |
| [47308023027](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47308023027) | consumer | 274 s | 421 s |

The last consumer runtime compile was about 88/162 s (Linux/Windows); native geometry about 57/154 s. This indicates expensive feature compilation and actual CAD qualification, not ordinary core tests. Keep fast and targeted module tests the everyday development path. Inspect measured cold/warm runs before changing cache or concurrency policy. No speed improvement claimed from adding measurement.

Acceptance: actual fast gate discovers all documentation tests and new timing test; same core/stub inventories retained. Timing is supplemental diagnostic evidence only and cannot authorize publication or override a failed gate.

## First candidate evidence

Exact head `3858461d08e22cb67f36066d48a8e27333572de1`, [fast 47311389865](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47311389865), Linux job 144967453522: 52 controller tests passed (47 prior plus four documentation and one timing test), 113 core and six explicit stub tests; 45s verify job wall time. Reconcile accepted parameter module #168 and repeat fast on combined tree. No compilation or qualification coverage removed.
