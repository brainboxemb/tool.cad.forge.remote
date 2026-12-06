# Change 0268 — Workspace Explorer and CBPF project descriptor

Issue #268. Maintainer approved 2026-12-06. UI reference: [Camcraft](https://github.com/NeoTech/Camcraft/blob/main/screenshot.png).

## Design

An optional `cbpf/proj.yml` lives alongside `model.py`, separate from catalog `model.yml` and repository `ci.yml`. Initial proposed schema: `schema: 1`, `entry: model.py`, `import_paths: [../../../components/**/cbpf]`. Paths are relative to the descriptor. Preserve normal S110 import order, wildcard expansion and isolation, not a custom Python resolver.

The first independent slice adds a local, dockable Explorer. Directory scanning is asynchronous and bounded; no implicit symlink traversal, remote grant, source overwrite or execution. Opening Python files reuses the existing guarded file transaction. YAML files are visible, but are not Python models and must not enter the CAD Run path. Refresh is explicit. Selection follows the active document; folder selection never grants Assistant access.

## Runtime dependency

[CBPF #556](https://github.com/brainboxemb/lib.py.cad.cbpf/issues/556) qualifies the import feature for standalone CPython; embedded source-only Runtime/WASM were unchanged. Full project support requires a shared runtime input contract, with explicit authorized source inputs for WASM. Do not silently run without import paths, synthesize source, or introduce a native fallback. Use a standard YAML parser with locked dependencies when implementing configuration; no hand-written YAML parser.

## Qualification

First slice: headless directory inventory and path tests, then actual UI open/refresh, dirty tabs, and independent remote permissions. Remaining: YAML read/write, project association, real multi-file runtime/validation, isolation and actual CAD acceptance on supported platforms. No qualification results yet.
