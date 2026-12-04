# Native associative parameter staging (#149)

Depends on the staged CAD consumer in #124. The shared runtime #66 has an
independently qualified opt-in typed declaration/reference mode, with
publication still denied. Before connecting it to the native adapter, this
trusted fixed fixture checks the actual pinned SolidCraft CLI.

Declare width_mm = 60 mm, create a centered 60 x 40 x 10 Box with a direct
width_mm reference, measure, save, terminate and independently reopen.
Observe the native user parameter and dependency, change width to 80 mm
only inside the reopened private process, and require 32000 mm³ and the
expected changed bounding box. The original saved file must remain byte
identical. No guest callback, desktop access, or publication.

The fixed two-call stage retains its existing quotas. Only this test
uses an explicit 12-request/28-frame/32 KiB input budget with the same
time, frame-size, output, workspace and cleanup limits.
Qualification: staging-host-adapter profile, real SolidCraft; no shared
runtime pin change. A later change may wire the typed guest mode only
after both this native evidence and the runtime revision qualify.

Runtime #66 merged at 64ce67e4c2780d62cda9b2d795a5d812c375fb93 after the combined WASM and fast core gates; integration extended qualification is in progress. This native fixture still uses the existing runtime pin. The draft targets dev for CI but must not merge ahead of #124.
