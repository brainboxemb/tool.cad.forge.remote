# Development plan

Native-first Forge CAD Remote; Plugin mode deferred.

| Stage | Gate | Scope |
|---|---|---|
| 0001A | fast | Build controller, command catalogue, document state, file guards and deterministic MCP peer. |
| 0001B | ui | Actual native editor, local control, file round-trip and screenshots; no RustPython or CAD host. |
| 0001C | runtime | Embedded RustPython and frozen Forge; compile trusted model source in memory. |
| 0001D | native | Native worker on Linux; independently reopen generated .sc and measure geometry. |
| 0001E | full | Actual shipped desktop binary and running SolidCraft; connect, build, invalid input, retained design. |
| 0001F | qualify | Linux full green first; Windows/macOS binary compile and native geometry; real GUI on those OS remains separate. |

0001A passed with committed Cargo.lock (run 46890867653, 5 controller tests, 9 core units, 2 stdio integration tests). 0001B passed (run 46891477319, 2 additional desktop units and the real Linux window scenario with keyboard/pointer, file round-trip, screenshots and explicit MCP stub build). Current focus: 0001C isolated native interpreter. No real geometry or cross-platform claim yet.

Native shared runtime is qualified independently at 6f92d9a707adcdb7b1d636072eadffe4e82152fb (run 46908688816). Step0001C now migrates the Remote to that exact shared crate and checks its adapter; dependency-refresh is a one-time explicit build before locked tests. Then native geometry (0001D), full Linux (0001E) and Windows-only preview (0001F) with packaged executable, examples, guide and evidence. macOS and WASM remain separate later gates.

2026-12-02 — Step0001D passed: locked Linux native gate [46911110285](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/46911110285), commit 8afdf4c5. All 9 build tests, 9 core units, 2 explicit MCP stdio tests and 12 runtime/adapter units passed. The six actual SolidCraft 0.53 worker scenarios passed (box, parametric_box, sketch_plate, component, invalid_dimension, syntax_error). Explicit --all-tools resolved the discovery failure. Evidence artifact 15622900503. No full desktop test or Windows binary in this run. Select full for Step0001E on Linux only; keep preview/Windows gated on its success.

2026-12-02 — Maintainer requests a developer-style portable first preview (no installer) with separate user_manual.md and developer_manual.md. Package both manuals together with the executable, manifest, native evidence and model examples; include the syntax-error example. Windows GUI remains manual acceptance. Preserve Linux full qualification before enabling Windows.

2026-12-02 — Full Linux run 46913653964 at 52dcec64: all core/runtime and 2 desktop units passed, actual full desktop binary built, all six independent native geometry/negative cases passed against that binary. GUI failed at initial screenshot: renderer callback timed out with both applications starting together under Xvfb (DRI3 warning, root cause not yet proven). Evidence artifact 15624898708. Candidate fix: keep presenting while capture is pending, explicitly raise/focus the actual editor window, start the real SolidCraft desktop after initial editor capture, preserve host output. No screenshot or geometry checks waived. Retry full Linux only with both manuals included; Windows remains gated.

2026-12-02 — Independent preflight during the ongoing full gate: compared the desktop test with SolidCraft v0.53.0 crates/ui-egui/src/control.rs. The direct transport dispatch does not expose file.new or document.list as RPC methods; both are engine commands and must be wrapped in engine.execute. Prepare that test harness correction without touching the actual Remote adapter or weakening assertions. Strengthen preview packaging to require the exact six named native scenarios, not a nonempty subset, with negative unit cases. Clarify Windows artifact name and control-token discovery in user manual. These changes remain unqualified until CI; do not cancel the active full run merely for the preflight.

2026-12-02 — Full retry 46916200476 at f0e3c100: 9 core, 2 MCP, 12 runtime and 2 desktop tests passed, exact desktop binary passed six real geometry cases. Initial real screenshot succeeded (execution advanced beyond it; native-editor.png retained in artifact 15625731751). SolidCraft started and answered document.revision. Gate then failed on unknown direct RPC file.new, precisely the preflight defect already corrected in c1d6431; activate that candidate, retaining both sentinel and tab assertions. Select preview: the generic workflow schedules Windows only if this exact commit's Linux full gate succeeds. No Windows GUI claim or release.
