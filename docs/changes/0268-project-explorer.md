# Change 0268 — Workspace Explorer and CBPF project descriptor

Issue #268. Maintainer approved 2026-12-06. UI reference: [Camcraft](https://github.com/NeoTech/Camcraft/blob/main/screenshot.png).

## Design

An optional `cbpf/proj.yml` lives alongside `model.py`, separate from catalog `model.yml` and repository `ci.yml`. Initial proposed schema: `schema: 1`, `entry: model.py`, `import_paths: [../../../components/**/cbpf]`. Paths are relative to the descriptor. Preserve normal S110 import order, wildcard expansion and isolation, not a custom Python resolver.

The first independent slice adds a local, dockable Explorer. Directory scanning is asynchronous and bounded; no implicit symlink traversal, remote grant, source overwrite or execution. Opening Python files reuses the existing guarded file transaction. YAML files are visible; double-click proj.yml opens a separate settings editor, never a Python model tab. Refresh is explicit. Selection follows the active document; folder selection never grants Assistant access.

## Runtime dependency

[CBPF #556](https://github.com/brainboxemb/lib.py.cad.cbpf/issues/556) qualifies the import feature for standalone CPython; embedded source-only Runtime/WASM were unchanged. Full project support requires a shared runtime input contract, with explicit authorized source inputs for WASM. Do not silently run without import paths, synthesize source, or introduce a native fallback. The candidate uses standard serde_yaml_ng 0.10.0 with serde and exact registry lock entries; no hand-written YAML parser. Schema 1 requires entry, defaults import_paths to empty and rejects unknown/duplicate keys and nonportable paths. Entry must resolve to a regular Python file within the descriptor directory; import path patterns can refer to sibling/parent directories but are never expanded or granted by this UI. Original YAML text is preserved; explicit save compares disk content and uses the existing atomic local save.

## Qualification

First Explorer slice head 211030247f842177b12730c421ad4e423be772d0: fast run 47684246158 succeeded (155 Rust unit tests including all three Explorer cases, 6 MCP stubs). It did not compile GUI. Subsequent project settings candidate adds YAML parse, association and save tests, local Open Project and text-based configuration editing. Project Run with nonempty import paths is blocked explicitly. Model validation for associated projects is not qualified. Second candidate head 13f2c9a920a496a41467a21ad34ae3f1c9be2d94: UI profile 47685250499 passed 158 Rust units, 6 MCP stubs, 5 desktop tests, and existing actual Linux UI regression. Prior run 47685118669 stopped at a portable manual link assertion, corrected before the green run. Subsequent implementation adds explicit no-clobber Create Project, ordered graphical import path list with Add/Remove/Browse/reorder, portable folder conversion, raw YAML mode and explicit notice of normalized formatting/comment loss for structured edits. Actual UI path-edit/save/reopen/remove regression and new headless tests are added but not yet qualified. Pending: exact-head UI gate, independent WASM lock, S110 reconciliation, real multi-file runtime/validation, isolation and actual CAD acceptance. Runtime design dependency tracked in brainboxemb/lib.rs.cad.forge.runtime#125. No final qualification yet.

## Graphical project settings qualification

Exact head `69d1b827cc1bef583984248caff8d2eb1611238e`, [47688070608](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47688070608): Linux UI profile passed; 159 core Rust unit tests, 6 MCP stubs, 5 desktop tests, actual X11 project path add/edit/save/reopen/remove and source-tab preservation. Real screenshot `native-project-settings.png` in [evidence artifact 16003957639](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47688070608/artifacts/16003957639). No native CAD, project import execution or Windows UI claim. Runtime project validation candidate #170 is independent. Next: independent WASM consumer lock and S110 reconciliation.
