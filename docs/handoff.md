# Handoff — development process reset

Previous all-platform CI combined dependency setup, embedded runtime, GUI and real-host validation before the smaller core was proven. Linux failed on a RustPython/pymath BigInt ABI mismatch; Windows failed preparing concurrent source paths. Candidate fixes exist but are not qualified.

Current PR #1: build controller and feature separation. Default profile fast; no runtime or GUI compilation. Earlier Native execution work remains a candidate, not an accepted stage. No plugin work is included. First run the fast profile; inspect report.json and stub logs, fix real failures, and commit the resolved Cargo.lock once verified. Then select ui or runtime explicitly. Linux native/desktop gates precede cross-platform qualification. Do not infer success from older runs.
