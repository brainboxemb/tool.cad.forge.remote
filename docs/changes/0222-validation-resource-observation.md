# 0222 — Validation resource observation

Issue #222; supports the packaging decision in #157. Both existing acceptance
paths now observe the exact self-test executable, rather than a synthetic
benchmark. Linux samples root and descendant VmRSS via procfs every 100 ms.
Report complete/partial samples, root/descendant/concurrent aggregate peak
and observed descendant count. Incomplete samples are excluded from peaks;
no complete sample or unsupported platform reports unavailable, not zero.

No additional product worker, dependency, cache lane, or default adapter
change. RSS can double-count shared pages and miss short-lived descendants
and peaks. It cannot establish native crash containment. Compare like-for-like
guest identity, build configuration and runner before selecting packaging.
Fast tests use a fixture proc tree; actual measurements require the existing
paired and linked acceptance gates.

Fast run 47368390423 passed. Select the existing paired validation acceptance profile for the first real measurement, then the existing linked validation profile for comparison. No new profile is needed.

Paired validation cross-platform 47368791836 passed. Select the existing linked validation profile for the corresponding real measurement; report measurements as diagnostics, not containment. Both acceptance reports remain archived.
