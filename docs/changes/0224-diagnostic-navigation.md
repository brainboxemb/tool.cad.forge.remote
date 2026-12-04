# Change 0224 — Diagnostic source navigation

Refs #224/#134/#119. Problems offers Go to line only for an invalid exact active model/revision with a positive existing source line. A move-only UI request retains model and workspace revision; resolve again before selection/focus. Character indices, CRLF exclusion, empty lines, no backend column unit assumption. Full-line selection, no source mutation, permission or execution. Headless boundary tests, actual Linux validation fixture uses a syntax error after a Unicode comment, verifies source/revision/AI-origin unchanged and old jump disappears after correction. Use existing validation-cross and final fast; no lock change.

First cross-platform gate 47371754056 failed compiling the UI: TextEditState::store consumes its receiver. Return from the scroll closure on successful navigation, so it cannot also execute a comment/region edit in the same frame. Preserve all tests. Headless core passed; rerun actual UI.
