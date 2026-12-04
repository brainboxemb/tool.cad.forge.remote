# Headless document commands (#159)

Independent modularity slice for #157. Extract the existing four in-memory document edit commands into the headless library: New, SelectTab, CloseTab and SetSource. Keep the existing Command validation, Workspace authority, JSON results and UI/remote guards. The Editor still clears its parameter state only after a successful operation. No file IO, new command, model store, CAD permission, UI behavior or runtime change. The headless handler also checks its input schema directly so it can be tested independently of Editor.

Add direct core tests for source revision and dirty guards, malformed parameters, tab switching and close, preservation on errors and rejection of unsupported commands. Retain the existing Editor integration and all other tests. Select Linux mcp-ui (core plus actual GUI/Assistant acceptance); Windows full integration remains required at the next relevant preview milestone. Restore fast selection after exact-head qualification; no dependency or lock changes.

## Evidence

Exact head `da82b9b0c99ef4458fa74c9e648f51a1f95e1446`, Linux [47296700462](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47296700462), job 144917986149, artifact 15823016534, aggregate green. Logs: 44 controller tests, 107 headless core tests, six explicit protocol tests, 111 feature-enabled core tests and nine desktop unit tests; both new document command tests passed in both core configurations. Actual mcp-ui gate completed. Existing separately gated tests retain their original selection; no claim of Windows or real geometry acceptance. No product source changes after qualification; restore fast profile.
