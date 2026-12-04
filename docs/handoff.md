# Developer handoff

Updated 2026-12-04. Read [design](design.md), [plan](plan.md), [AGENTS.md](../AGENTS.md) and the applicable issue/change before editing. [Log](log.md) preserves historical evidence; replace this handoff when the current state changes, do not append polling history.

## Current baseline

- Work in `dev`; `main` is a minimal MIT landing branch, not yet a qualified product release. Short-lived issue branches squash into dev. No release authorized.
- Cargo app 0.1.0; Rust 1.99.1; SolidCraft 0.54.1; shared runtime pinned by `ci.yml` to `d2d26fec4284ad60c4674bd5ce4b448c6ae57b93`, Forge DEV Step0077. Do not update these pins during documentation or modularity work.
- Document-first editor with docked or OS-window Assistant, one Workspace and shared command path. Native Run is trusted-local only, stages real SolidCraft geometry and opens a verified separate tab. No AI-origin Run or production general WASM execution.
- Current Assistant preview includes a separate validation worker: automatic syntax check and explicit isolated model/IR validation, neither runs CAD. Linked candidate #164 is not accepted. Forge DEV distribution license remains UNKNOWN ([upstream #359](https://github.com/brainboxemb/lib.py.cad.forge.DEV/issues/359)); development continues, no release authorization.
- Latest exact integrated preview: [47314908499](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47314908499), dev `2e2b1cb9`, Linux and Windows green; jobs 340s / 317s. [Windows portable artifact](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47314908499/artifacts/15829893511). Manual Windows/provider/multi-monitor acceptance remains open. This preview predates #178.

## Next actions (in order)

1. Documentation baseline #166 merged (`5a8b2492`), fast [47307494423](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47307494423) green: canonical design, manuals, historical archive, 64 byte-identical renames and all 74 numbered documents indexed. Continue #165 with [release readiness](release.md) and actual module boundaries. No new portable artifact from this documentation gate.
2. #172 headless control transport and #168 headless parameter state merged. Native consumer 47308023027 (Linux/Windows), MCP UI 47309082054/47309382035 and final fast 47309715555/47311041400 green. Continue small independent module refactors. #174 corrected documentation-test discovery and added measured subprocess timings. #115 headless file IO merged after Linux/Windows mcp-cross 47312651480 and fast 47313543436. #176 native/Assistant Rust cache lanes passed cold and warm consumer gates 47312029911/47313322495; warm jobs 228 s Linux / 296 s Windows against 274/421 s previously. See [measured evidence](changes/0175-feature-cache-lanes.md); final fast 47314587698 passed and #176 merged. #178 execution scheduling merged after Linux/Windows consumer 47314162330 and final fast 47321742484. #180 narrative gate merged after fast 47322363414 (56 controller, 124 core and six stub tests). Actual code-change integration and narrative-only PR/push evidence are still required. #182 retires the obsolete SDK probe after actual MCP UI qualification; Runtime workspace migration remains separate. Keep fast as default; inspect actual compile/cache costs without dropping coverage.
3. Runtime #83/#95 documentation and Cargo workspace migration are separately owned work. Resume Remote #164 only after a cleaned, independently qualified runtime library is available. Current draft contains candidate lock and adapter changes; CI has failed at planning, so no successful linked build yet.
4. Preserve #154/#156 typed staging fixtures and #117 temporary native trace draft as historical candidates; do not merge stale branches or expand model-specific modes. Reuse geometry/reopen assertions for the new generic runtime path. #164 remains blocked on the independently qualified library. See [Rust standard](rust_standard.md).
5. Produce a new exact integrated Linux/Windows preview only after its full gate; manual acceptance and release are separate.

## Guardrails

Default `build.yml` selects fast; CI policy and pins live in `ci.yml`. Never lower tests to get green. Keep actual CAD geometry/reopen evidence distinct from fake peers and validation. Preserve model IDs, revision/dirty guards, local run confirmation, permission scope, staged rollback and no native fallback for untrusted source. Keep third-party notices and exact lock. Do not modify the Runtime repository during Remote-only cleanup.
