# Atomic Step0077 runtime and API consumer update (#134)

Depends on #133 (combined docking/API discovery). Runtime #56 merged as
3a63dfaa8a54862d0037026d8d95ea4b1d8dd5f0 after native Linux/Windows
qualification 47193913036 and combined Wasmtime qualification 47196656664.
Use this immutable runtime revision (not the unmerged syntax-only branch).
The accepted Forge source is b54cb6c0c267fe2c4a6695e985156bc78d1f9f34.
Upstream build evidence 0e6dbaaf12150706650bcea272887331b4a07611,
manifest Git blob 5348adf1c0afd5e4f942aaf83483a739952503c3,
modeling.json Git blob cadb7af4ec767ed6ed5ebcdc6ed7032199ac3654.
Transfer unchanged bytes; destination Git blob must equal upstream.
All 96 existing operation IDs remain and nine are added (105 total,
11 categories, eight geometry types). No lockfile or SolidCraft target
change. The runtime pin and provenance/modeling artifact change atomically.

Retain previous native consumer cases and ACP assertions; exercise every
public operation ID/category/geometry lookup within existing output bounds
and verify representative new Tube, Contour2D.copy and Shape.shell operations.
Retain mismatch denial for actual previous S63 source identity.
Run combined Linux and Windows Assistant preview, preserving native CAD,
MCP and docking gates. Candidate only until #133 is accepted and this
branch reconciled on dev. No new execution grant, no syntax integration,
no claim of manual Windows acceptance. Forge-owned skills and diagnostics
remain separate work within #134.

2026-12-03: first S77 consumer run 47200244464 passed 107 feature and seven desktop tests, but native consumer_bracket failed HOLE_ENTRY_NOT_FOUND. The consumer fixture was the S63 blob 413e075b79a9ed520aeeab92db4223bd1fdb8554. S77 upstream qualified example blob 34fb2d3ae1ee35d83c84c3e48b63fd455e0a0059 uses Down in the XZ contour and positive extrusion; the physical bbox, volume, hole positions, parameter edits and all independent assertions are unchanged. Transfer the exact upstream S77 example without weakening the native acceptance. Also carry #133's byte-preserving Windows checkout fix. Re-run combined gates.

2026-12-03: exact S77 integrated consumer passed full Linux/Windows gates twice (47202464471 and 47206510620, same product tree). CI #138 is merged, with targeted PR and full post-integration dev policy. Reconcile all S77 product blobs unchanged with new CI, replacing only the immutable runtime pin in ci.yml and retaining mcp-cross for the PR. This gate verifies current API discovery, model operations and ACP on both platforms. Full native/Assistant preview will run on the merged dev commit; do not re-run the entire old gate merely for CI-policy reconciliation. No product assertion or packaging gate removed.

2026-12-03: targeted Linux/Windows MCP reconciliation run 47209485113 also passed. All seven CI optimization slices for Remote/Runtime plus timing summaries are now merged. Preserve the exact qualified S77 product files against final Remote dev 875ec83eda9513236a9300bfe731a665f509983e; only CI policy reconciliation and immutable pin, fast PR gate, full native/Assistant extended dev qualification with new scheduler after integration. Do not re-run the old full PR profiles for unchanged product blobs.
