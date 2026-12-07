# Change 0228 — Controlled validation resource comparison

Refs #228/#157/#222. S77 separate Linux observations used different guest bytes and cannot determine the default. Explicit Linux-only comparison profile: the pinned Runtime builds and qualifies the existing worker once. Its fresh guest manifest and actual bytes must match the worker identity and both consumer builds. Do not prepare a second guest. Both existing application binaries use the same source revision, Cargo locks and debug profile; both are built before any measurements. Fresh processes, three trials each, counterbalanced order, existing self-test cases, no-sibling linked verification, sampled RSS and elapsed medians. Reports retain per-trial hashes, partial samples, case results and all lock digests. No application, default adapter, cache implementation, runtime pin or lock changes. This is diagnostic only; crash containment and desktop responsiveness remain separate. Stacked on #223; no merge without actual Linux measurement and final fast.


## Actual same-runner qualification

Run 47377050902 passed all six actual self-tests, using the identical Step0085 guest SHA256 `e1f782476fd19799f0ed9f5405beec3727e53cd9c146c66c0a3499b2dabc4570` and Runtime 047b3cb82f7ed2468fb508ceacf670e257d87153. App/worker hashes were stable within each adapter.

| Observation | Paired | Linked |
| --- | ---: | ---: |
| Total executable bytes | 151426912 | 158781448 |
| Trial sampled aggregate RSS (bytes) | 783601664 / 815861760 / 777211904 | 836423680 / 804941824 / 809975808 |
| Median sampled aggregate RSS (bytes) | 783601664 | 809975808 |
| Trial elapsed seconds | 12.699 / 12.522 / 12.207 | 13.315 / 13.487 / 14.164 |
| Median elapsed seconds | 12.522 | 13.487 |
| Partial samples per trial | 0 / 0 / 0 | 1 / 1 / 0 |
| Maximum observed descendants per trial | 1 / 1 / 1 | 0 / 0 / 0 |

Linked eliminates the worker executable and child process but is not faster or smaller in this measured workload. These are fresh-process self-tests on one Linux runner, not desktop responsiveness or native crash containment. Do not select the default solely from these measurements. Keep #157 open for the packaging/failure-containment decision. Restore fast; reconcile parent #223 and current dev before integration.

Reconciled independent Problems navigation #225 without changing the comparison or measurement implementation. Previous actual controlled comparison 47377050902 remains the measurement evidence. Default remains fast and the paired worker is unchanged.

Reconciled independent consumer-owned CAD admission #235, no change to the comparison implementation. Earlier reconciled fast 47395147186 passed; final fast and integrated normal preview required.
