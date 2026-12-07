# Change 0280 — One runtime for validation and CAD

Issue #280; follows #157/#279 and Runtime Change 0084.

The linked preview removes the executable but still embeds two guests and compiles two engines. The unified Runtime has a single ABI 4 guest with separate validation and execution entry points. Use a single lazy Runtime instance; never grant a validation request a CAD handler. Keep offline validation and compile on a worker thread. Serialize access because the epoch watchdog is engine-wide.

## Independent preparation

Keep ValidationService revision handling, debounce, project priority, worker channel and outcomes. Add owner-controlled dispatch to its existing poll method. Even while dispatch is disabled, reconcile workspace revisions and consume completions. Expose actual in-flight work separately from pending work; pending validation does not own the engine. Existing poll delegates with dispatch enabled. Two deterministic channel tests cover stale source, explicit model requests, project invalidation and priority, and unsuccessful completion. This preparation changes no active consumer or permission.

## Consumer acceptance

- Adopt only an independently qualified permanent Runtime pin, with unchanged CBPF S117 and dependency graph.
- Reuse the same lazily compiled instance for both services. Do not start a deadline-bound CAD Run behind validation; drain completion, then permit Run regardless of validation outcome. Suspend new validation dispatch during CAD work. Keep UI responsive.
- Product execution and validation evidence must identify the same ABI 4 digest. Keep ABI 3 legacy fixture regression test-only. Verify one embedded module in the actual artifact; retain all native, private CAD, publication, editor and Assistant acceptance.
- Measure compressed artifact, compile/startup and CI time; no speculative deadline, quota or security changes. Retire trusted native path only after separately proven actual CAD parity.

No consumer switch in this preparation. Scheduler fast qualification 47890844403 passed (168 Rust core tests, including both new deterministic tests, and six MCP stub tests). Add an independent ABI 4 identity projection and byte-level embedding guard: both identities must reference the same qualified module/lock; verify one exact byte sequence and reject any separately built legacy test guest in the product. This checks known module bytes, not arbitrary executable contents. Four negative/positive guard tests run without CAD. The guard will be wired into actual packaging during integration; no packaging switch yet.


Owner admission preparation: distinguish a leased shared runtime from ordinary execution/file busy flags. Connect and Run (including dirty-draft confirmation) are disabled only while dispatched validation owns the shared engine; editing, saving, diagnostics and mode/configuration remain available. No successful validation requirement. The existing dual-engine composition continues to supply false. Use the existing validation thread with the same qualified 32 MiB native stack reservation as CAD execution; this is virtual stack reservation, not an observed resident-memory cost. No new scheduler or process. A headless test covers availability; actual GUI wiring and unified host remain the next integration step.

Owner-admission preparation fast 47894065673 passed. Reconcile with qualified one-executable #279 and rerun fast before integration; no ABI switch or new pin yet.


Integrated consumer implementation: the existing PreviewBackend is the single lazy Arc/Mutex Runtime owner, cloned into the existing validation service and CAD job. No second guest include in integrated mode. Connect and validation share initialization; stage and validation reject overlapping acquisition without waiting. Owner availability prevents starting Connect/Run behind in-flight validation and suspends new validation dispatch during staged CAD work. Editing remains independent; a validation result is not a permission gate. Validation never receives a CAD handler. The existing Assistant-only/legacy comparison keeps its original zero-import adapter; this slice changes the integrated product. Existing source and project validation tests run against the unified runtime in that build. Actual qualification and package migration are required; no release claim.

Build and package integration: one ABI 4 guest is built and qualified by the pinned Runtime, projected into both product identities and embedded once; the integrated guard checks exact known bytes and rejects fixed/legacy dynamic test-only modules in the distributed executable. The existing private qualification retains 13 fixed/legacy dynamic cases, and all 31 named/generic/catalog/project cases plus publication and actual editor use the unified guest. Standalone WASM qualification also prepares ABI 4. No source or test inventory reduction. Runtime DEV exact pin `dbab968bc8585b8cf6a42dfb6933fabbd8b1f797` passed Linux/Windows permanent gate 47893073998 and stable MAIN promotion #185 / 47895579762 (`c946e3f15310a7d1890a2e8d719293e4ef9d8659`, identical Git tree). Only the explicit Git host pin is changed in both lockfiles; no registry dependency or CBPF snapshot update. Fast first, then actual cross-platform integrated qualification.

Fast 47896354559 passed before actual integrated compilation. Add real editor witness: offline syntax validation of the authored model leaves CAD sentinel unchanged, then local Connect must reuse the already compiled Runtime (no compile event). Required package evidence records reuse; existing nine editor cases remain. Run the existing 19 linked validation cases on the qualified native stack; reuse that compiled instance for clone/overlap checks rather than creating another expensive JIT test. Actual qualification pending.
