# #309 — Document-scoped desktop transaction observation

The current Run uses a private headless document, saves a temporary .sc, then opens it in the desktop. The maintainer requests elimination of this duplicate SolidCraft execution path. The probe is only a fixed qualification experiment, not a production adapter or a replacement for the existing gate.

Pinned SolidCraft v0.57.0 source supports the MCP execute document selector (explicit ID), file.new with new_tab, document.activate, edit.checkpoint / edit.restore_checkpoint and clean targeted document.close. The latter refuses dirty tabs. Source inspection does not establish actual desktop behavior.

The Linux consumer gate creates a fresh unsaved fixture document, reactivates the existing unsaved sentinel, builds and measures a box only in the background target, verifies it independently over the desktop control connection, tests invalid target and guarded close refusals, restores the checkpoint and observes whether the target is clean enough to close. The original document's revision, geometry and inventory are checked. No forced close, save/open or additional CAD process in the probe. A refused dirty close after restoration is recorded as a blocker, not treated as successful cleanup. The disposable desktop is terminated by the existing fixture.

This does not establish atomic ownership, protection against concurrent changes, full native fixture parity, or a generic Runtime authorization boundary. Coordinate the shared transport and inspection contract through Runtime #186 and Remote #123. No production execution changes or pin changes in this PR. Qualification pending.
