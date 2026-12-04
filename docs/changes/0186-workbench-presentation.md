# Separate workbench and source presentation (#186)

Refs #165/#157/#179. Move the actual source editor presentation and eframe App implementation from the composition root into ordinary source_ui and workbench_ui modules. Preserve bodies, UI order, exact controls, semantic commands, revision and grant policy, owner state and worker polling. No new state, executable, dependencies, Runtime or layout change. Keep main responsible for composition and shared dispatch. Actual Linux mcp-ui and final fast required, with integrated native preview on dev.

## Evidence

Actual Linux mcp-ui and aggregate ci passed at candidate `a9d086cf` ([47324872805](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47324872805), verify 186 s). Source view and App implementation bodies preserved, except module visibility/imports. `main.rs` 951 → 486 lines. Restore fast for final gate; integrated preview remains required after merge.
