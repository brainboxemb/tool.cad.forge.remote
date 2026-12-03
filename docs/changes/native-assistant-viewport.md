# Native Assistant viewport (#128)

Follow document-workbench #146. The primary OS window owns the document.
Introduce a separate native Assistant viewport as an explicit user choice
(Separate in the Assistant header, or --assistant-window at startup).
It is a presentation mode of the same Setup/Chat and model owner, not a
second application, process, runtime, session or model store.

Use egui immediate viewports, supported by the existing eframe dependency,
to keep the owner on the GUI thread. The viewport has a stable ID and its
own title, input and window-manager close event. Dock returns to the
document workbench without disconnecting. Closing the separate window
uses the existing Assistant close/revoke path, never document close.
Add agent is rendered in the viewport that owns the Assistant.
Separate viewport control rectangles are tagged to avoid confusion with
document-local coordinates. If native viewports are unavailable, fall back
to the non-overlapping dock, not a simulated floating window.

This first opt-in slice retains the existing Tools > Assistant behavior
and legacy internal undocking for compatibility with the current GUI
acceptance fixture. The next migration changes the normal default to
side-by-side and removes the internal overlays; do not claim that migration
is complete. Persistence and multi-monitor placement remain separate.

Qualification: retain all existing GUI, Assistant, validation and native
gates. Add a Linux X11 smoke test that starts the actual Remote executable
with the native Assistant option, proves two distinct OS windows,
independently moves/resizes the Assistant, sends its actual window-manager
close event, checks the document survives, and closes the document normally.
No agent launched by the smoke test; real connected native viewport
interaction and manual Windows/multi-monitor acceptance remain required.
No new model or execution authority, dependencies or credential handling.
Do not merge before #145 and #146 and exact reconciled qualification.

2026-12-03 — Initial mcp-cross 47226148151 passed on Linux and Windows at
7a4eea9. Linux artifact 15782779762 proves independent native window geometry
and close behavior. Windows previously tested only compilation and ACP process
lifecycle. Add an actual Win32 desktop smoke gate: enumerate only the spawned
Remote PID's visible windows, independently move/resize and close the child,
verify the document geometry and survival, then close the document. Use this
in the targeted Windows gate and extended Assistant preview gate. No external
agent or credentials; do not silently skip a missing GUI environment. Manual
connected session, DPI and multi-monitor placement remain separate acceptance.
