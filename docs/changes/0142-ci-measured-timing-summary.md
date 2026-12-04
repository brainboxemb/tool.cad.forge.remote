# Expose measured CI timings per platform

2026-12-03: user asked why qualification takes so long. The controller
already records per-action wall time, but the setup time and the overview
were hidden in long logs. Keep a separate runner-setup.json containing
measured provisioning duration and explicit package counts; retain it
with the existing build evidence. Render a concise GitHub job summary
for the selected profile, platform, setup, every recorded action and
total action time. For native geometry include actual cases, worker
count, wall time and sum of case times. Partial/failed evidence must
remain visible; no raw source, path or error/log content in the summary.
Summary failure must not change actual qualification status.
Fast PR gate verifies renderer and common CI plumbing. No test,
runtime, lock or product changes.
