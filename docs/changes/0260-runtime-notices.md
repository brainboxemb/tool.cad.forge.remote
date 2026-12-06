# Change 0260 — Include exact pinned Runtime notices

Issue #260; release blocker from #179. The existing portable package omits the linked/embedded Runtime MIT, RustPython MIT, Python PSF license and exact upstream CBPF source-status record. Both current S85 and S103 pins already contain these four committed files.

Reuse the existing package and checksum mechanism. Read the four files from the exact pinned Runtime Git commit, not mutable checkout bytes; require its HEAD and the source-status CBPF revision to match the package identity. Copy the original bytes into LICENSES/runtime. Include their hashes and source identity in the package manifest; ordinary SHA256SUMS covers them. Reject missing or mismatched notice inputs before replacing the output. Preserve UNKNOWN/no-redistribution status without interpreting license approval. These notices are not the complete third-party distribution inventory.

Tests: actual local Git fixture, dirty working notice ignored in favor of exact committed bytes, wrong pin, missing notice and wrong CBPF revision rejection. Existing package tests and actual platform package verification remain required. No pin change, release, version bump, authorization or new build profile. Prepare this separately from the active internal S103 preview; no qualification rerun or dependency on this branch for that preview.
