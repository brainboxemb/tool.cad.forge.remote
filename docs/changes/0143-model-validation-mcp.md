# Revision-bound Assistant model validation

User-facing model_validate accepts only an authorized opaque model ID and
its exact revision. It requests isolated full model/IR validation and
returns pending/checking/valid/invalid/unavailable with explicit stage,
bounded diagnostics and cad_executed=false. Repeated calls on the same
revision observe the same job; they never schedule a second completed job.
Syntax success alone is not model success. Edits invalidate old results.
Unavailable worker is reported explicitly. No file, GUI, CAD, execution,
or publication authority; existing assistant-origin run guard unchanged.

The optional service reference is passed through the model grant owner
only; legacy read/proposal sessions cannot call the new tool. Tests cover
scope, stale revisions, blocked mutation state, idempotency, exact stage,
no run record and no active tab changes. Initial qualification uses
an injected validation callback and existing supervised process fixture;
the actual packaged guest is a separate integration gate. The production
UI supplies the actual service in the next slice.
