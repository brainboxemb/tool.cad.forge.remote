# Change 0271 — Project source preparation and shared Runtime integration

Refs #268, integrated Explorer/Settings #269, Runtime #125 / #171 / #172.

The independently qualified Explorer and Project Settings foundation is in DEV. This follow-up owns local project input and integration with the shared preprocessor and sandbox. No additional settings UI, project format, import resolver or CAD engine.

The local editor captures the configured entry's current buffer, saved project descriptor, explicit Explorer workspace boundary, and other open Python buffers within that boundary. The shared Runtime preprocessor discovers the actual dependency closure, not Remote. If the configured entry is not active, select it before Run/Validate Project; preserve normal active-script semantics and do not silently execute a helper or another model. A descriptor without an enclosing Explorer folder only has its own directory as local boundary. Use Open Folder on the containing catalog to permit sibling project imports. No automatic remote/Assistant permission grant.

Capture is an immutable local input, not a second Workspace. Keep original bytes and workspace revision. For execution, check entry admission and all actually resolved dependencies against the existing Assistant-origin restrictions, including previously saved Assistant paths. Never use native fallback. Project validation is isolated and does not authorize CAD. Subsequent project Run integration must bind the complete prepared input to the existing owner-controlled stage; retain private save/reopen, stale owner/revision, publication and rollback checks. Do not expose local paths/source to remote clients.

Initial independent tests: correct descriptor/entry, unsaved helper buffer, excluding unrelated workspace tabs, saved Assistant-origin paths, explicit workspace boundary, standalone behavior. Actual preprocessing, validation, private CAD and publication require the qualified shared Runtime pin and separate native geometry evidence. No product pin change in the initial capture slice.
