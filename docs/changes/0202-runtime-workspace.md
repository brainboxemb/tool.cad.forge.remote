# Change 0202 — Consume consolidated Runtime workspace

Refs #202/#179/#157/#163; Runtime #95/#100/#102. Candidate uses exact qualified Runtime main c8a7b0ddb169c85d9a92737101f045a018533f99. Prior dev pin d2d26fec4284ad60c4674bd5ce4b448c6ae57b93 stays until acceptance. Forge source inventory, native interpreter, root contract and Python runner blobs are identical; all old external package identities from the native, host and guest locks are present in the new unified Runtime lock. No Forge, SolidCraft, RustPython, Wasmtime or toolchain upgrade.

Keep the temporary trusted native path (requires checkout-local frozen inputs) and the existing process worker. Consume the public staged host in the actual separate CAD test crate via ordinary Cargo git/rev, rather than a nested experiments path. Preserve the product lock byte-for-byte; qualification lock changes only to the exact host Git source, no external package identity change. Runtime workspace uses one lock, standard target directory and schema-2 worker manifest; verify exact identity/lock before and after preparation. Keep existing cache scope, not a new binary cache system. The test-only host lock remains separate until the generic host integration, to keep normal fast builds light.

Acceptance: controller tests, locked native/core builds, full assistant-preview Linux/Windows (including 21 native cases, all GUI/ACP and worker acceptance, checksummed package), actual wasm-cad 13 existing cases including unsupported symbolic denial, locked dependency-license metadata on both OS, final fast and integrated dev. Check exact Git host dependency graph against locked identities, not the unrelated guest/native members of the upstream lock. No new production CAD execution grant, worker removal, release or change in Runtime repo. Direct product linking #164 follows on this qualified baseline.

## Initial candidate
Qualification pending; no claim of success yet.
