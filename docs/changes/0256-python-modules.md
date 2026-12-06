# Change 0256 — Python infrastructure module ownership

Issue #256; maintainer approved 2026-12-06. Establish build, CI, release and verification module ownership before S103 preview #254. Preserve shared workflow entrypoints, root action graph, product source, Cargo locks, frozen reference inputs and current Runtime pin. Move all existing tooling unit test files, retaining assertions and adapting only checkout-relative paths. Root product qualification scripts remain until their cross-language references are reviewed. Add metadata and test relocation inventory. Require all original tests, independent installation and Linux/Windows qualification before integration. Shared coding-style enforcement is a subsequent commit within this change; no release or consumer repin.

Status: initial structural candidate, not qualified.
