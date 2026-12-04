# Document-first default and native-only undocking (#128)

The maintainer explicitly wants a normal document window and an Assistant
beside it, not SolidCraft's drawing background with overlapping windows.
The primary OS window permanently owns the document tabs, source, file
actions and diagnostics. Opening Assistant normally creates a right-hand
dock; Undock moves the same Assistant session to its own OS viewport;
Dock returns it. The Editor cannot float over the workbench. There is no
legacy overlapping editor/Assistant window. Setup and review dialogs
remain transient dialogs, not document/Assistant containers.

Use a two-state placement enum (Docked / Native) rather than independent
booleans. A backend without native viewport support stays docked and
cannot request native undocking. Reopening retains the chosen placement
for the current application session; disk persistence and monitor-aware
positioning are subsequent acceptance work. Keep the existing shared
Workspace, model validation, permissions, session lifecycle and execution
owner unchanged.

Acceptance: migrate the real Linux GUI suite to the docked default, prove
document/diagnostics and Assistant controls occupy distinct columns,
move a connected session to its actual native window and back, assert
source/tabs/session unchanged, retain real prompt/stream/cancel/config,
model validation and revocation tests. Keep independent Linux/Windows
native window geometry and close gates. Native GUI smoke does not prove a
real provider session; Windows Codex and multi-monitor acceptance remain
manual. No new dependencies, runtime pin or execution permission.

Prepared from the qualified #147 candidate while the preceding dev
portable preview runs. Integrate only after #147 merges and requalify
against the exact dev tree. Update user/developer manuals and changelog.
