# Change 0258 — One reviewable Runtime revision update

Issue #258, follow-up to #179 and Runtime #162. Build module ownership follows #256/#257; keep this candidate independent of the active module migration and preview #254. No pin change, packaging, release or workflow policy change.

## Contract

Use `python -m buildctl.refresh_runtime --revision <full-sha> [--apply]` from the Remote checkout after installing the build module. Require a clean caller checkout and exact coherent current pins. Prepare the new candidate in a temporary Git worktree, reuse the existing Runtime checkout helper, update the three declarations, and let standard Cargo update the two independent locks. Reject unrelated changes to package records and source/checksum identities; the narrow ordinary-update path intentionally stops when a new dependency graph needs review. Verify both locks with locked Cargo metadata. Default is review-only and prints the candidate diff. Apply changes only the five verified tracked files, without commit or release. Never delete or overwrite a caller's existing dependency checkout.

## Acceptance

Real temporary Git worktree tests cover no-op, preview, apply, dirty checkout, inconsistent pins, unrelated dependency changes, resolution failure and existing .deps preservation. Fixture tests use a controlled Cargo stand-in; actual Cargo resolution against a qualified Runtime revision is separately required before merge. No actual Remote repin in this change.

Initial local Linux fixture execution: all seven real Git-worktree transaction tests passed in 0.279 s. Source and test blobs matched the pushed candidate exactly. Cargo and the upstream checkout/lock helper were controlled stand-ins, not a real Runtime/Cargo integration; no claim of actual Cargo resolution. Review tightened immutable caller HEAD binding, exact manifest bytes, staged/unstaged tracked-file detection and application after successful worktree cleanup. Added rejection coverage for caller branch advancement, manifest mutation and unrelated checksum changes. Stacked draft #259 targets #257 only to keep the active module migration separate. Reconcile onto dev after #257 acceptance before ordinary CI and real Cargo qualification.
