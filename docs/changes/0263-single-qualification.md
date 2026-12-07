# Change 0263 — Single qualification for dev → main

Issue #263; paired Runtime #90. Maintainer explicitly prioritizes removing duplicate qualification before further publication. Previous promotion #262 closed unmerged.

## CI and promotion: one qualification per exact source

Normal work branches use the selected profile in build.yml (normally fast); a durable dev push executes the full ci.yml extended_profile on its configured platforms (Remote: assistant-preview / assistant-preview-win; Runtime: extended / validation-worker-extended-platform). Narrative-only changes may select the existing plan profile and do not qualify a new binary. No new profile, cache or artifact format is needed.

1. Merge the reviewed work branch into dev after its normal CI. Wait for the exact dev push CI to finish green. Record its run link.
2. Open a same-repository dev → main PR. The existing CI plan checks the event's exact main/dev parents and identical Git trees. It queries the GitHub CI workflow's latest push run for that exact dev SHA, requires successful plan, every configured platform and aggregate ci, the matching qualified-profile step in ci and the existing retained platform evidence artifacts. A successful lookup records the reused run ID in the plan log; verify/qualify jobs are skipped and aggregate ci checks this explicit reuse result. All missing, failed, stale, unavailable, different-tree, different-profile or untrusted PR evidence falls back to the existing full plan.
3. Review the exact base/head and green ci before a normal merge commit. Do not squash promotion or merge a changed head. No automatic merge or permission change. The maintainer reviews changes to CI policy before dev integration; exact source/tree includes the policy and pins, so evidence from a different policy/source cannot qualify the candidate. This is not a substitute for branch protection or protection against a malicious authorized maintainer.

Inputs: GitHub's PR event JSON, checked-out merge commit, root ci.yml plan, read-only GH_TOKEN and GitHub's existing Actions metadata. Output: optional promotion_run (exact successful DEV CI run ID) and normal aggregate ci status. No custom receipt files, new scripts, artifact downloads or external service. Explicit workflow dispatch and release-specific exact-main binary builds remain independent; do not relabel dev binaries as main. The previous Runtime diagnostic archive-audit prototype is not part of this path.

If the exact dev run was narrative-only, absent or expired, complete the full promotion qualification instead. No assertion or platform requirement is removed. Ordinary contributors cannot use a fork PR to obtain reuse. The actual CI procedure is in .github/workflows/ci.yml, and the small check belongs in the existing modules/ci/src/buildctl/ci_support.py.

Acceptance: unit tests for exact match and all mismatch paths; qualify both repositories on existing CI; demonstrate actual reusable promotion and unchanged fallback, record timing. No release or pin change. Implementation and actual CI evidence pending.
