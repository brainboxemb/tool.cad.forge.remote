# Document-first Remote workbench (#128)

Maintainer direction 2026-12-03: Forge Remote is a document application, not
a CAD viewport with windows layered over the drawing. The normal layout
must put the ForgeScript document and Assistant beside each other; the
Assistant must not obscure the document or Problems. The main OS window
owns the document tabs, source, diagnostics and local file/Run actions.

## Incremental delivery

1. Correct the existing docked layout: reserve the Assistant column before
   the document diagnostics, so the Assistant uses the full workbench height
   and diagnostics belong only to the document column. Keep a usable minimum
   document width, allow diagnostics controls to wrap, and retain all existing
   model, session, docking, close and permission behavior. Qualify against
   the existing real GUI docking and model validation tests.
2. Make side-by-side the default when opening Assistant. Update the GUI
   acceptance expectations explicitly (initial docked state and transitions);
   verify editor and diagnostics are reachable while the Assistant is active.
3. Replace in-canvas floating windows with native OS viewports for intentional
   undocking, initially Assistant as a child viewport and the document as
   the primary OS window. Keep one owner of Workspace, Execution, Assistant
   session and validation state; no second model store or CAD worker. Route
   viewport input, repaint, focus, screenshot evidence and close requests
   explicitly. Closing the Assistant revokes its grant using the existing
   lifecycle. Closing the document retains Save/Discard/Cancel behavior.
4. Persist layout mode and safe window geometry, with reset and off-screen
   recovery. Verify native Windows move/resize, independent focus, monitor
   placement, reconnect, close, dirty source and layout restoration; also
   qualify Linux. No dependency or security policy change in slice 1.

Do not claim native windows from the current egui::Window implementation.
Slice 1 intentionally retains current startup defaults until the coordinated
GUI-test migration in slice 2. This work is stacked on validation #145 but targets dev to activate the
existing CI triggers. Do not merge before #145 has passed and merged.
Reconcile and repeat qualification after the parent merge. Preserve all validation,
native CAD, Assistant and authorization gates. Existing native preview
remains independent. No CAD execution permission introduced.
