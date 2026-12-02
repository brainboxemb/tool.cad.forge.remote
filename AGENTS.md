# Agent instructions

- Develop on Linux first, in approved batches of related changes. main and dev are permanent lanes; step branches target dev by squash. Qualify before release.
- Read docs/plan.md, docs/handoff.md and the applicable change. Keep evidence current; do not claim unrun tests passed.
- Root build.yml defines named actions, dependencies, profiles and pinned inputs. python -m buildctl runs the same graph locally and on CI. Do not duplicate build logic in workflow YAML. Inspect --dry-run before choosing expensive gates.
- Default PR profile is fast. Use explicit [ui], [runtime], [native], [full] or [qualify] prefixes or workflow dispatch at meaningful checkpoints. A title change alone is not a CI trigger; select before the next grouped commit. No duplicate push/PR builds. Cancel obsolete jobs. Cache tool and source inputs.
- Gate order: build-plan tests -> headless Rust units -> deterministic MCP stub -> isolated UI or embedded runtime -> actual CLI geometry -> full desktop e2e. Stubs never prove geometry. No platform matrix before a successful Linux full gate. Native binaries must be built separately per OS using the same Cargo.lock and Forge inventory.
- Ordinary fast tests must not compile egui or RustPython, download Forge sources or SolidCraft, or open a GUI. No production stub paths that silently succeed. UI and RPC commands share real logic.
- Retain per-action timings, reports, lockfile, logs and real screenshots (where supported). Cargo.lock is committed; use --locked. Update it only during an explicit dependency change. No merge or release on red qualification.
- Independent branding; Plugin mode deferred. Trusted scripts only; no automatic execution on open. Do not weaken existing diagnostic or rollback checks.
