# Cache identity for unified Runtime preparation (#303)

Actual integrated #297 (48044205340) restored exact legacy shared target cache on each OS, but compiled the upstream host again (2m29s Linux / 3m38s Windows); unified preparation 223.575/308.969 s. Earlier #282 PR 47897852043 populated the PR merge-ref cache; permanent DEV 47912120905 then created a same-key legacy validation cache (guest only). Subsequent permanent 48043727395 hit that key and skipped saving. Separate PR/cache scopes explain the earlier miss; immutable exact key prevents storing newer ABI4 host dependencies into the legacy cache. Standalone private #300 48044946492 implicitly builds unified Runtime but the configured shared cache did not cover that action: 314.877 s preparation, 545.283 s controller total. These measurements do not establish warm ABI4 speed yet.

Use the existing shared input path and Actions key output. Distinguish the ABI4 guest+host build family with one optional configured action list and a fixed variant in the identity hash. Legacy keys remain byte-identical. All real integrated and standalone CAD profiles share the ABI4 key for exact Runtime/toolchain/OS/arch; ordinary fast has none. Preserve Cargo fingerprints, fresh exact guest manifest/hash, all upstream Runtime tests, real CAD/GUI/owner acceptance, locks, permissions and shared workflow. No new cache system, no cache of qualification reports.

Qualification: actual existing Linux wasm-cad-private, 44/44 regression IDs at unchanged DEV baseline; compare cold/warm on same PR ref, retain actual command timing and exact evidence. No merge or performance claim until measured. Keep #297 integrated retry independent.

Initial run 48050872067 failed only Ruff formatting of the new assertion; applied exact formatter line-wrap diff. Retain the failed gate.

## Cold qualification — 2026-12-08

Run 48051129664 passed actual Linux private CAD (44/44 cases, no desktop/publication claim). Artifact 16163662329 independently downloaded; ZIP SHA-256 `12ff1dfbe820fee398fe285db05555d74eb92b5988b59ab0e8bbc6198e77183f`. Plan and runner emitted unified key `b39799cd1d084c7f734eda04aac80ce253540bf7a1a6a5c59098003f1ce5f2f0`; actual cache miss followed by save under exactly that key. Pinned Runtime, CBPF and SolidCraft unchanged. Cold shared-runtime-unified-guest command 336.099 s; wasm-cad command 195.941 s; private action 532.123 s; summed controller actions 578.368 s. Host graph 185/188 and exact 44-case inventory retained. This documentation-only commit requests the same private profile on the same PR merge-ref, to measure warm restoration without changing the build implementation. Warm result must be observed before claiming speedup or merging.

## Warm qualification — 2026-12-08

[Run 48053075670](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/48053075670) passed on Linux at head `0c9a3ff57cb173082a1b5c30c06882c75d4ec467`, merge checkout `028d39491d98958ee87c64c9d869258206529ff0`. Compared to cold head `1ab4f1d4`, the only changed file is this change record. Both runs use the same DEV base and profile. Verified exact shared key restore (b39799cd…f2f0) and exact core input cache restore (ec34b03c…e318); both had missed in the cold run. The warm run also restored the Rust dependency cache. Read both runner logs: 44 successful CAD case lines in each, identical ordered (group, case) inventory (13 historical + 31 other cases; the unqualified short name "fresh-recovery" occurs in two groups). No reduced fixture set.

| Measurement (runner log, seconds) | Cold | Warm |
| --- | ---: | ---: |
| Shared Runtime command, log timestamp interval | 336.080 | 80.428 |
| Private WASM CAD controller action, log interval | 532.134 | 171.558 |
| Entire controller invocation, Actions step duration | 578.582 | 195.686 |
| Real private CAD suite | 61.7 | 77.4 |
| Cargo Compiling lines (not unique package count) | 400 | 4 |

The controller step was 66.2% shorter; Runtime preparation approximately 76.1% shorter. These are cold-to-warm measurements, not an isolated causal estimate for the new cache key alone: the core cache also changed from miss to hit, and runner variation is evident in the CAD suite. The host/guest profile compile times reduced from 122/158 s to 4.9/7.0 s in the logs. All actual checks still ran. Evidence artifact [16163961923](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/48053075670/artifacts/16163961923), server-reported archive SHA-256 `40d82880475c9af7dbdc47c433fe8f422a23985c60ddabcfc176fee9aa7b2d18`. Archive contents not independently downloaded/parsed in this session; the case comparison and timings above come from the runner logs. No Windows, integrated desktop or DEV-cache portability speed claim. Restore ordinary fast selector for final review; do not merge while the current combined #297 qualification is active. Reconcile change index and qualify the combined baseline after #297.


## Incremental development turnaround — 2026-12-08

Maintainer target: a usable incremental application build within five minutes, separate from full release qualification. Exact combined run 48097058135, Linux/Windows `build/report.json`: application Cargo build 4.582/11.141 s; desktop-build action 10.427/22.906 s; shared Runtime preparation 227.035/408.890 s despite legacy shared cache hits; native geometry 94.604/250.828 s; WASM CAD gate 252.204/512.609 s; summed controller actions 888.936/1389.859 s. The primary delay is preparation and verification rather than ordinary application compilation. The previous cold/warm #304 benchmark remains valid for the measured Linux private profile. Reconcile current DEV without modifying its product code or lock; the three CI implementation/test files are unchanged on DEV since the original PR base. Run the existing fast integration gate; do not merge while the active #316 product qualification uses the prior DEV baseline. A warm integrated Windows result and five-minute development turnaround are not yet demonstrated.
