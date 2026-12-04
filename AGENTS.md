# Agent instructions

- Develop on Linux first, in approved batches of related changes. main and dev are permanent lanes; short-lived work branches target dev by squash. Qualify before release.
- Read docs/plan.md, docs/handoff.md and the applicable change. Keep evidence current; do not claim unrun tests passed.
- Gate order: build-plan tests -> headless Rust units -> deterministic MCP stub -> isolated UI or embedded runtime -> actual CLI geometry -> full desktop e2e. Stubs never prove geometry. Configured PR qualification retains Linux-first gating; explicit dispatch can run selected platforms independently. Full qualification still requires every applicable gate. Native binaries must be built separately per OS using the same Cargo.lock and Forge inventory.
- Ordinary fast tests must not compile egui or RustPython, download Forge sources or SolidCraft, or open a GUI. No production stub paths that silently succeed. UI and RPC commands share real logic.
- Retain per-action timings, reports, lockfile, logs and real screenshots (where supported). Cargo.lock is committed; use --locked. Update it only during an explicit dependency change. No merge or release on red qualification.
- Independent branding. The agreed final execution route for both GUI and Assistant is the shared Forge RustPython/Forge WASM runtime, with Remote as Wasmtime host and SolidCraft adapter via MCP; the original plugin uses its host WIT adapter. The existing native runtime is a temporary trusted-script preview, not a second production execution route. Preserve its guard until the WASM path is qualified. Do not develop native Python security workarounds, introduce a separate agent CAD engine, automatically execute on open or weaken diagnostic/rollback checks.

- Follow the Forge/CAD library pattern: root ci.yml is durable configuration (branches, roots, actions, profiles, runner prerequisites, cache and evidence). Root build.yml only selects the desired profile. Do not select by PR title. Workflow dispatch may explicitly override selection. Default build.yml is fast; Linux first and qualify other platforms only at meaningful checkpoints.
- Keep .github/workflows/ci.yml and .github/actions/build/action.yml identical between Runtime and Remote. Generic workflow supports configured Linux-first CI and independent explicitly selected runners; action resolves/setup/cache/run/publish only. Project-specific implementation belongs under modules/ci/src/buildctl, not inline shell. Run python modules/ci/run.py --dry-run or --profile fast. Keep public functions first, private helpers below.

## Module boundaries and independent tests

- Prefer ordinary modules and a shared Rust runtime library; keep the application composition root thin. Do not introduce a DLL, executable, protocol or separate process merely for code organization or asynchronous work. Process isolation must answer a demonstrated containment requirement; document and qualify it before changing the boundary.
- Keep model/document state, run orchestration, validation scheduling and permission checks independent of egui, provider login, runtime VM and real CAD wherever possible. Use injected adapters and focused module tests; retain actual GUI/CAD integration gates. Avoid creating a crate per small module or duplicating a service for the Assistant.
- Do not use reduced fixture inventories, fake successful adapters or cached evidence as substitutes for required qualification. Compile shared dependencies once per compatible target; prefer existing targeted profiles over extra CI jobs.

## Autonomous continuation

- Work through as many approved steps as possible in each work session. Do not stop merely to report progress or ask for approval already given. Inspect CI results, diagnose failures, implement and test fixes, update documentation and proceed to the next gate whenever evidence permits.
- While an external gate is running, work on independent approved preparation without cancelling that gate. Use the smallest risk-appropriate build profile; never bypass a required acceptance gate. Stop only for a genuine user decision, missing access/evidence that cannot be resolved, an actual manual acceptance milestone, or execution limits. Clearly state outstanding blockers and the next concrete action; never imply unattended continuation.
- Keep docs/user_manual.md and docs/developer_manual.md current with executable behavior; include both in portable previews. Notify the maintainer when a qualified Windows artifact is available for manual acceptance. No installer is needed for the initial developer preview.

## Milestone integration and PR size

- Use bounded PRs around independently verifiable milestones, not one PR spanning the entire roadmap or a new PR for every small correction. Group related fixes needed to pass the same gate.
- When an approved milestone is qualified, record exact evidence and squash merge its work branch into dev. Promote stable dev milestones to main via separate merge-commit PRs at meaningful checkpoints. Start subsequent milestones on a fresh branch from dev. A stable branch may contain a clearly scoped experimental preview; it does not imply a production release or unsupported functionality.
- Do not hold a qualified foundation in draft solely because a different repository or later feature is unfinished. Automated platform acceptance and manual Windows usability are separate milestones. Preserve the exact qualified preview binary and evidence for the manual test; keep manual acceptance explicitly outstanding until performed.
- Do not change a running gate's head or an immutable runtime pin just to tidy history. Record an independent follow-up on a separate branch if appropriate; integrate it after the active gate. Continue with the next approved milestone rather than stopping merely after a merge.

## Issue-driven development and changelog

- Use normal GitHub issues as the work queue. Record maintainer feedback, defects and features in an issue before implementation; group related feedback in one issue where it forms a coherent change. Include acceptance criteria and relevant reproduction/evidence.
- Create a short-lived branch from dev named `issue/<issue-number>-<short-description>`. Other established prefixes (`fix/`, `feature/`, `docs/`, `chore/`) may be used for clearly scoped work, with the issue number when applicable. Do not introduce `step/NNNN-*` branches or numbered workflow steps for routine work. Existing numbered change documents are historical references, not branch names or competing work queues.
- Open one linked PR per coherent issue, using the issue number in its title/body and a GitHub reference. Preserve review/CI history; do not make a PR for each small correction. Close an issue after its actual acceptance criteria are met, not merely when code is written. Keep pending manual acceptance explicit.
- Keep root CHANGELOG.md current in the same PR as each user-visible change. Use an Unreleased section with Added, Changed, Fixed, Removed as applicable. Record actual behavior changes, not CI polling or every internal commit. Historical previews are not tagged releases. At explicit release preparation, move accepted entries to a dated version section; never invent a version, tag or release.
- Keep AGENTS.md, user/developer manuals and changelog aligned. Use plan/handoff for roadmap and technical evidence, not as a replacement for issues or changelog. Keep the existing dev/main integration and autonomous continuation rules.

- Original project contributions are MIT licensed. Preserve third-party copyright and notices, use independent branding, and include LICENSE, NOTICE.md and LICENSES/ in new previews. Do not treat source attribution as a complete dependency distribution audit.
