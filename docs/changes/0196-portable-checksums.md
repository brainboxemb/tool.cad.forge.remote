# Change 0196 — Standard portable file checksums

Refs #196/#169/#179. Emit standard sorted SHA256SUMS for every regular file in the existing qualified preview directory except the checksum list itself. Verify the copied application and validation worker against original qualified hashes, then verify the complete file set and contents. Reject changed, missing, extra, symlink, junction, non-regular, case-ambiguous and non-portable names. No new executable, archive format, dependency, profile, lock, Runtime pin or publication authority. Integrity is not authenticity or licensing approval.

Acceptance: independent tests for deterministic standard output and denial cases, existing package fixture verifies the real packaging function, fast; actual native/Assistant Linux and Windows portable integration remains required, including artifact checksum list. Do not claim a final GitHub ZIP hash from the pre-upload directory. Reconcile pending #188 workspace and #192 metadata before integration.

Initial fast 47331678521 passed. Reconcile with accepted workspace #188 and dependency licenses #192, retaining the workspace-aware identity readers and exact locks. Select existing assistant-preview for full Linux/Windows package qualification; restore fast before integration.

## Actual package qualification

- Reconciled candidate `55fd925d0502c74f461d4aa9fa8c67f6df77b8db`: full Linux/Windows assistant-preview [run 47336528021](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47336528021) passed.
- Independently downloaded both ZIP artifacts and verified their entire regular-file inventory against SHA256SUMS: 36 hashed entries per platform, no missing/extra/mismatched or duplicate entries.
- Linux artifact 15841893755, SHA256 `b6e7226b4cbd8211c09986ea7d94aac6227c209127b84189f0558b95b703c31f`; Windows artifact 15842258209, SHA256 `459cf644bda05c7639b378e3f671b02b37a2edcdd43020108f89d3e8e3515373`. Both archive digests matched GitHub artifact metadata.
- Reconcile #199 Windows fixture correction and #201 documentation, record user-visible package behavior and restore fast before integration. Actual integrated dev qualification remains required. These artifacts are qualification previews, not a release or distribution-rights approval.
