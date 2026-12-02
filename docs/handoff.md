# Handoff — development process reset

Previous all-platform CI combined dependency setup, embedded runtime, GUI and real-host validation before the smaller core was proven. Linux failed on a RustPython/pymath BigInt ABI mismatch; Windows failed preparing concurrent source paths. Candidate fixes exist but are not qualified.

Current PR #1: build controller and feature separation. Default profile fast; no runtime or GUI compilation. Earlier Native execution work remains a candidate, not an accepted stage. No plugin work is included. First run the fast profile; inspect report.json and stub logs, fix real failures, and commit the resolved Cargo.lock once verified. Then select ui or runtime explicitly. Linux native/desktop gates precede cross-platform qualification. Do not infer success from older runs.

First reset evidence: run 46889693793, commit 4b0dcd03, Linux only. Five Python plan tests, seven Rust core units, one separately selected stdio stub test passed. Controller action total 6.682 seconds (validate 0.215, dependency bootstrap 2.572, core units 3.680, stub 0.215). Secondary job skipped. No Forge/host downloads or GUI/runtime compilation. Lock SHA-256 9ab21f5d41df45086643ad9a42236a2d5d2fe846bb3a8547e6eba534cd1e5fc7; lock is in the linux-evidence artifact.

Next process batch separates the actual execution lifecycle from egui and tests it with an injected backend, adds standard Native MCP peer cases, and restores the original concurrency group to cancel legacy queued all-platform runs. The separate runtime gate still needs a RustPython type-inference correction at native.rs (new_runtime_error literal) observed in pre-reset run 46887775017. Do not mix this runtime repair into the process gate.
