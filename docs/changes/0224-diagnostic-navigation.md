# Change 0224 — Diagnostic source navigation

Refs #224/#134/#119. Problems offers Go to line only for an invalid exact active model/revision with a positive existing source line. A move-only UI request retains model and workspace revision; resolve again before selection/focus. Character indices, CRLF exclusion, empty lines, no backend column unit assumption. Full-line selection, no source mutation, permission or execution. Headless boundary tests, actual Linux validation fixture uses a syntax error after a Unicode comment, verifies source/revision/AI-origin unchanged and old jump disappears after correction. Use existing validation-cross and final fast; no lock change.

First cross-platform gate 47371754056 failed compiling the UI: TextEditState::store consumes its receiver. Return from the scroll closure on successful navigation, so it cannot also execute a comment/region edit in the same frame. Preserve all tests. Headless core passed; rerun actual UI.

Validation-cross 47372761317 passed both OS; actual Linux test diagnostic-navigation-exact-revision passed. Reconcile S85 dev 3844fe11: retain the exact ACP reference sidecar and the independent navigation assertions, both change records and all source-navigation code. Repeat validation-cross with the new pinned guest, then restore fast.

S85 actual Linux navigation passed 47374727521. Windows first attempt failed the unchanged npm ACP discovery deadline; exact failed-job rerun passed, aggregate green. Reconcile integrated private named stage and handoff: only overlapping source change is independent lib module export. No navigation or fixture assertions changed. Restore fast; final integrated preview required after merge.

Combined with S85 WASM editor: validation-cross 47388632871 passed Linux and Windows. Reconciled independent validation resource instrumentation from #223 without changing navigation code or assertions. Restore fast; integrated preview remains required.
