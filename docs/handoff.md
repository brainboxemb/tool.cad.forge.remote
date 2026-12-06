# Developer handoff

Updated 2026-12-06. Read [design](design.md), [plan](plan.md), [AGENTS.md](../AGENTS.md) and applicable changes. Historical evidence belongs in [log](log.md) and [change records](change-index.md).

## Current S110 project integration (#266/#268)

- CBPF S110 `d17d63ae42947a008421ad4675164cb48761a9f5`, 157-operation reference. Explorer and Project Settings #269 integrated. Runtime ABI 3 and preprocessor on qualified MAIN; Remote #271 actual Linux multi-file Run qualified and integrated. Cross-platform durable baseline at `40ab65acd2d7ab72a8e742c31bacc84e0b726d31` passed [47701245698](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47701245698).
- #272, Runtime MAIN `532e33b1745912a2e92c00ad57253cd08295c6af` (#175): paired application project validation passed [47704266868](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47704266868) at `2821c41e` on Linux and Windows, with ten actual binary cases (four project cases), unchanged permissions and separate Assistant observations. Restore fast; exact linked comparison acceptance remains separate.
- Prioritize one integrated portable Windows app, not an interim native preview. #273 actual Windows WASM private gate: Linux green; Windows failed because retained upstream staged guest controller used a suffixless host path (Runtime #176/#177). No Windows WASM acceptance yet. After qualified Runtime repin and #273, reconcile the integrated editor/package lane (#247, Change 0274) and qualify the exact executable with all native, Assistant, validation and actual WASM UI gates. No default Run switch, general CAD command grant or public release.

## Latest qualified S103 preview

- Exact candidate #254, run [47661403451](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47661403451): all 24 native CAD cases, paired validation and platform-specific Assistant gates passed Linux and Windows. [Windows ZIP](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47661403451/artifacts/15992693096) / [Linux ZIP](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47661403451/artifacts/15992717506); archive and per-file hashes independently verified. Runtime pin 1125ffdcd1390c3636ba57cdc3717e4fd597f6e7 (accepted Runtime main ancestor), CBPF S103 4b14c5f7ca50a64c79bac759205d8f6207c45551, SolidCraft 0.54.1. Trusted local native preview, no general Windows WASM Run or AI-origin execution; manual Windows provider/UI acceptance separate. First public release still requires exact versioned main, notices and upstream redistribution decision (#260 / CBPF #359). Prioritize release delivery, not optional CI or dependency-updater work.
- Module ownership #257 integrated on dev 442861b3, durable Linux/Windows run 47660237569 passed; default profile fast.

## Integrated baseline

- main 0cafd02 (#233): Step0085 developer preview, Linux/Windows promotion gate 47379410599 passed. Manual Windows/provider/multi-monitor acceptance remains open; no release or tag.
- dev 5c69b2db (#245), after 040b9ddb (#241): experimental Linux editor WASM Run, consumer-owned literal admission, Problems navigation, resource observation and controlled comparison, actual native catalog Simple Box and consumer parameter policy (test-only grant). Native CSG body-effect gate 47403245189 passed; authored WASM CSG not yet verified. Integrated previews 47398065742 and 47400871727 passed Linux/Windows; [Windows preview](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47398065742/artifacts/15873544159) is regular native/Assistant, not Windows WASM Run.
- dev 8132de9c (#238): integrated public Runtime: exact Runtime main 24351490284465c5debe08dcd7ea4c0eaf1f14c3, Forge S85 c3458f1360f5f3eaba64eef70535c8489f975e6c, 112 operations/9 geometry types, SolidCraft 0.54.1. Actual Linux generic CAD/editor 47396551414 and linked validation Linux/Windows 47399815616 passed; reconciled #241. Combined gate 47404715255 and final fast 47441774796 passed; merged. No default Run switch, AI-origin Run grant or distribution license resolution (Forge DEV #359). Keep default paired validation worker (#157).

## Active integration and next actions

- #256 / [Change 0256](changes/0256-python-modules.md): the four independent module installations, 95 permanent Python tests, Ruff and native/Assistant Linux/Windows preview at 957e7301 are qualified (47635978401). The retained actual Linux WASM CAD/editor profile must also pass before integrating the relocation; restore fast afterwards. Do not repin or publish a release as part of this cleanup. S103 #254 and the other open experimental drafts retain their original branches pending reconciliation.

1. #242/#243 actual unchanged catalog Simple Box through the public Runtime: six private cases and actual local editor original/height variant, read-only parameter observation passed combined gate 47442519982; final fast 47444131702 and merged f6086103. Earlier timeout remains tracked in #246. Do not equate native qualification with actual WASM execution.
2. #244/#245 generic owned-body create/change/consume policy integrated; authored CSG private 47442357447 passed five cases; editor candidate #248 combined 47445293750 failed in first old native save (5000 ms ReadTimeout) before new editor tests. Exact combined rerun 47445839906 after the host save fix. No per-shape runtime modes or geometry implementation. Existing quotas until measured need.
3. #249 Windows private native staging prerequisite: cross gate 47443368073 passed all six Windows actual CAD cases after separating host-only save deadline (#246); exact consumer lock and non-test build passed 47444380858; reconciled cross gate 47445726910 passed. Final fast then integrate #249; no Windows WASM claim. #251 prepares 18 actual public Runtime private cases, full Linux GUI plus Windows private gate. Windows WASM preview #247 after CSG Cube; then actual parameter UI edits, broader catalog and HUB75 models. No native fallback.

## Guardrails

Default build.yml fast; ci.yml owns policy and pins. Preserve source/desktop identity, permission, deadline, rollback, exact lock and actual geometry gates. Do not treat stubs or cached evidence as geometry. No release without approval.
