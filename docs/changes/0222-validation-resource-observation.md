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

Reconciled with qualified API-browser dev. Earlier linked selection had no recorded workflow; rerun it on this head. Emit the already archived identity-bound resource report as one machine-readable CI log line as well, so paired/linked results can be inspected without downloading a ZIP. No change to measured process or acceptance thresholds. Requalify paired after linked to obtain a directly comparable logged observation.

Linked cross-platform 47371423719 passed. Linux Step0077 same pinned guest e686f9cd: binary 158020224 bytes, 34.003 s, sampled aggregate RSS 657391616 bytes (338/338 complete samples, zero descendants observed). Windows acceptance passed with resource observation unavailable. Run paired adapter on this same pinned baseline and logged report before comparing; no default worker change.

Paired rerun 47373943702 passed Linux and Windows. Linux Step0077 app 100765552 B + worker 50255536 B, 29.794 s, aggregate sampled RSS 649367552 B; 297/297 complete, one descendant. Linked report 47371423719 measured 657391616 B and 34.003 s. Same Forge/Runtime source pins, but actual guest hashes differ (linked e686f9cd, paired 61fd728b). These are independent observations, not a controlled adapter comparison; no packaging decision or crash containment claim. #228 owns same guest/same runner controlled comparison at S85. Reconcile instrumentation exact code with S85 dev; restore fast and preserve integrated preview gate. Historical values remain bound to S77.
