# Remote Python infrastructure

Four owned Python distributions share the `buildctl` namespace. Every owner has its own source, tests, metadata and CI declaration. Root `ci.yml` remains the authoritative action graph; owner declarations describe impact, not extra CI jobs. The checkout launcher and the two direct shared workflow scripts retain their existing paths.

| Owner | Scope |
| --- | --- |
| [build](build/README.md) | Immutable Runtime and Forge source preparation, build identity |
| [ci](ci/README.md) | CI configuration, action orchestration and runner provisioning |
| [release](release/README.md) | Preview packaging, immutable inventory and dependency licenses |
| [verification](verification/README.md) | WASM and paired validation qualification |

Run the complete tooling test gate with `python modules/ci/run.py --profile plan`. The current Rust, SolidCraft and actual GUI/native qualification gates are unchanged. Existing product test scripts and fixtures under `tests/` are intentionally retained until their cross-language path dependencies are reviewed.
