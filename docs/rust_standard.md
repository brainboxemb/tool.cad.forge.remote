# Rust standard — Remote application specifics

The shared [Rust repository standard](https://github.com/brainboxemb/lib.rs.cad.forge.runtime/blob/dev/docs/rust_standard.md) is the common direction. Remote #179 applies it without creating a second build system or changing the approved Runtime pin. Dev is leading; main is a stable snapshot.

## Current structure and transition

- Root Cargo.toml / Cargo.lock describe the actual native application. Use standard Cargo incremental target reuse and locked builds after preparing the pinned runtime and any required frozen inputs. Ordinary edits should rebuild our code, not unchanged dependency graphs.
- The current validation worker and WASM CAD harness use the immutable old Runtime experimental layout. Runtime #95 is consolidating guest and host crates and workspace/lock; do not assume paths or ABI from unqualified dev. #164 must be rebuilt against the independently qualified public library. No extra executable for simple modularity; process containment is a distinct decision.
- Keep shared dependencies cached once per compatible target, toolchain, profile and feature graph. Existing Rust cache lanes separate native and Assistant builds; no additional custom binary cache. A prebuilt separately version-bound WASM guest is a distribution artifact, not proof of Cargo qualification.
- The superseded synthetic MCP SDK probe has full equivalents in the actual application listener suite; #181/#182 removes its extra crate/lock after actual MCP UI qualification; final fast required. The existing WASM CAD harness proves real native staging and must be retained or migrated to ordinary regression tests with equivalent cases. The final generic runtime route must not grow permanent model-specific Box/parameter/hole host modes.
- Use the existing plan, fast and targeted integration profiles. #180 uses the Python-only plan on an exact first-parent diff of approved narrative Markdown only; other changes and explicit dispatch retain normal gates. The cheap gate does not generate or qualify a new portable binary. Packaged manuals and license/release inputs are deliberately outside that allowlist.
- The main promotion must contain a coherent qualified source baseline, not abandoned experiments. Retain historical evidence via immutable Git commits. Main promotion uses a normal merge commit, not a release, tag or distribution authorization. The current dev pin is still the old Runtime compatibility route; Forge DEV license remains UNKNOWN.

See [developer manual](developer_manual.md), [design](design.md), [handoff](handoff.md), and [release policy](release.md). Scope-specific gates and measured timing belong in the numbered changes, not repeated in this standard.
