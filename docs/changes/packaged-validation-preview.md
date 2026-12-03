# Packaged validation worker in the Remote preview

Stacked on Editor Problems #144 and Runtime #59. The candidate runtime
pin is an immutable Step0077 commit on #59; replace with the merged
qualified runtime commit before integration. Build the actual standalone
worker from the pinned runtime controller and verify manifest, guest
identity, executable checksum and unchanged locks. Compile the Remote
with the matching identity; use the fixed sibling worker. Build acceptance
exercises the actual Remote binary, supervised process, actual isolated
WASM, revisioned model grant, syntax error, invalid Forge API, valid model,
private/stale refusal, and no CAD execution. Preview packaging requires
both exact executable hashes and paired acceptance proof in addition to
all existing geometry and Assistant evidence. No new run permission.

Use targeted validation-cross (no native geometry) for this integration
PR; combined assistant-preview includes the same worker acceptance and
full original native tests. Worker Cargo targets cached by pinned runtime
identity; always re-run qualification, do not restore build reports.
The runtime's own source helper owns Wasmtime compilation. Keep the
preview experimental, check third-party runtime/Wasmtime notices before
stable distribution. Manual Windows GUI remains separate.
