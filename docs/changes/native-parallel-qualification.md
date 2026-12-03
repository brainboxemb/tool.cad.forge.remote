# Parallel native geometry qualification

2026-12-03: based on the parallel CI scheduling change. The previous
consumer preview spent 149s Linux and 166s Windows in serial native
geometry, despite each case owning independent headless processes.
Run the same 21 cases with 3 Linux / 2 Windows / 2 macOS workers,
configurable in ci.yml and bounded to 1–4. Standalone script defaults to
one worker for reproducibility and comparison. Start long independent
cases first. Every case gets a distinct root including the initial design,
all staged edits and reopened measurement files. Keep every existing
geometry assertion, source-preservation assertion, error code and Windows
subsystem check. No parallel live desktop session or CAD publication.
Each child retains existing timeouts; the owner alone writes evidence
after each completion, preserving failures and exact binary hash.
Final report retains original case order, wall time, sum of case times
and worker count. Packaging still demands all original cases pass.

Qualification must compare actual Linux/Windows combined preview evidence
with the prior serial baseline; if SolidCraft exhibits shared-state or
resource interference, keep the platform at one worker rather than
waiving tests. Unit test bounded scheduling, independent directories,
failure retention and complete results. No product or test-contract
changes. Stacked on CI #138, do not merge before parent and full preview.
