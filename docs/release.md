# Release and distribution

Status: release preparation policy, not an authorized release. As of the 2026-12-04 repository audit the GitHub Releases inventory was empty, Cargo version is 0.1.0, and main is a landing branch. Current CI packages are development previews. See [handoff](handoff.md) for the actual development baseline and [plan](plan.md) for dependencies.

## Version and compatibility

Use Semantic Versioning for Forge CAD Remote independently of Forge DEV and the shared Runtime. Root workspace.package.version is the single application release version; update the corresponding local package identity in Cargo.lock only as part of explicit version preparation. Package metadata is inherited, not repeated in a second version file. An app version alone never identifies the exact runtime or CAD compatibility. A release must have a qualified main commit, a matching Cargo version, a dated changelog section, a tag and a GitHub Release only after explicit maintainer approval. Previews keep their development build identity; do not rename a preview ZIP into a release.

Record the following for each supported platform/architecture:

| Identity | Source |
| --- | --- |
| App version and exact commit | Cargo.toml, build identity and embedded --version-json |
| Shared Runtime version and immutable revision | ci.yml and manifest build_identity.runtime |
| Forge DEV step, package version and revision | frozen inventory / build_identity.forge; same provenance for modeling reference |
| Rust toolchain and dependency locks | rust-toolchain.toml, Cargo.lock, pinned runtime lock evidence |
| SolidCraft target and tested asset | ci.yml and actual native test evidence; distinguish target from connected desktop version |
| Runtime ABI and guest identity | qualified Runtime compatibility record; current Assistant package records validation worker identity, guest SHA-256 and the consolidated Runtime lock hash |
| Package platform / architecture / features | build_identity and manifest; no implied support for untested platforms |
| Exact binary and package hashes | existing manifest binary_sha256, validation_worker executable_sha256 where included, and SHA-256 of final ZIP/asset |
| Automated and manual evidence | exact CI run/artifact, native/Assistant case reports and manual acceptance record |

If a future versioned Runtime release is used, preserve the immutable resolved revision and relevant artifact hashes in addition to its human-readable version. Do not silently retarget a tag.

## Current packaging contract (implemented)

The existing build controller creates `build/preview/` only after checking the exact executable against native-headless-evidence.json. All 21 currently required native cases must be present and passed; the app's embedded identity must equal build/build-identity.json, checkout revision and runtime pin. A changed binary or stale evidence is rejected.

| Manifest status | Contents and gates |
| --- | --- |
| experimental-native-preview | Default native editor, real geometry, manuals, examples, changelog, project license/notices and native evidence. No Assistant/validation worker. |
| experimental-assistant-preview | Combined native and incoming-mcp build; actual platform-specific Assistant evidence, exact paired validation-worker identity/hash and validation-acceptance, plus original native evidence. |

The Assistant variant includes validation-worker.json, validation-acceptance.json and assistant-preview-evidence.json. Windows GUI/provider acceptance is still manual, not equivalent to Windows native/process tests. The packager also emits BUILD_ID.txt, manifest.json and SHA256SUMS. The standard checksum list covers every regular packaged file except itself, and the complete inventory is verified after copying qualified binaries. On Linux, run `sha256sum -c SHA256SUMS` inside the extracted preview; on Windows, `Get-FileHash -Algorithm SHA256 <file>` can compare individual entries. Checksums detect corruption, not authenticity or release authorization. See [developer manual](developer_manual.md) for the local build profiles.

## Release candidate gates

1. Complete outstanding repository and Runtime cleanup; review actual application design and permission model. Do not promote generic WASM execution or remove the current worker before qualification.
2. Select a bounded release scope and compatibility matrix. Ensure changelog, README, user and developer manuals describe exactly those features. Reconcile dev/main via normal merge commit; never rewrite history or bypass qualified PRs.
3. Build exact candidate with committed locks on each supported platform. For current combined preview, use assistant-preview and its Windows secondary assistant-preview-win; require Linux GUI, actual native CAD/reopen, Assistant protocol, validation and Windows native/ACP process gates. A candidate for a different runtime or packaging architecture must qualify the replacement, not simply reuse an old profile's evidence. Run all relevant gates after integration.
4. Perform [Windows manual acceptance](acceptance/windows-preview.md) on the exact artifact, including real provider and native-window usability for the Assistant variant. Record pass/fail/not-run per supported feature. Do not claim a provider, platform or layout mode as supported without evidence.
5. Finish the distribution inventory below. Generate final asset checksums, preserve exact CI run/artifact provenance and verify extracted package on supported machines. Do not assemble a release from binaries from different runs.
6. Obtain explicit version/release approval. Move accepted Unreleased entries to the authorized version/date; qualify the actual versioned main tree and publish exactly those assets with checksums, compatibility and known limitations. No tag or release from an unqualified branch.

## Generate the source inventory

Use the same profile convention as Forge Runtime:

```sh
python modules/ci/run.py --profile release-inventory
```

This writes build/release-inventory.json from the exact immutable Git commit: package/version, product lock and separate qualification-only lock identities, input hashes, Rust toolchain, shared Runtime revision and SolidCraft target/checksums. It needs no Cargo build, Runtime checkout or CAD. It deliberately does not resolve a moving upstream branch or claim the locked package list is the actual linked-binary SBOM. The independently maintained Runtime supplies its own frozen source, guest and licensing inventory for the pinned revision. Combine exact candidate reports and actual target metadata during release review, not merely matching version strings.

## Third-party distribution inventory (open)

Original Remote contributions use MIT. LICENSE, NOTICE.md and LICENSES/solidcraft-MIT.txt and LICENSES/subc-jobobject-MIT.txt retain known source attribution. The current notice explicitly does not cover the complete linked dependency graph. This is not a completed license audit.

Use `python modules/ci/run.py --profile dependency-licenses` to generate `build/dependency-licenses.json` on each supported host. It uses locked Cargo metadata for native/Assistant application and the separate validation worker host/guest graphs, verifies all relevant manifests and locks against exact commits, records declared licenses, bounded notice-file hashes and missing metadata. It neither compiles nor runs CAD. The worker and guest graphs are separately reported against the same consolidated Runtime workspace lock; the test-only harness is excluded. No legal approval is implied.

For each exact release build record the actually selected target and feature graph. Cargo metadata and cargo tree are inventory inputs, not a proof of legal compliance. After the controller prepares the pinned checkout and sources, examples for Windows x86_64 are:

```sh
cargo metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc --features incoming-mcp
cargo tree --locked --target x86_64-pc-windows-msvc --edges normal --features incoming-mcp
```

For Linux use x86_64-unknown-linux-gnu; for a native-only package omit incoming-mcp. Save the exact command, toolchain, lock hash and output per candidate. Distinguish normal target dependencies from build/dev dependencies and review static/native libraries, assets and bundled source not represented by Cargo. Record package, version/revision, provenance, applicable license expression, chosen license where alternatives exist, required notice/license/source obligations and included files. Missing or unknown licenses block release until reviewed.

The separately built current WASM worker has one Runtime workspace lock covering its host and guest crates, plus the frozen RustPython/Forge/stdlib source inventory. Obtain the actual distribution notices and version/ABI evidence from the independently maintained Runtime (#83); do not duplicate or silently relicense those materials here. Repeat the inventory for the final linked dependency graph if the worker is replaced. SolidCraft is a separate user-installed host, not bundled in the Remote preview; retain attribution for any adapted source regardless.

Review the extracted package contains all required notices and texts, both manuals and exact manifest/evidence. The source and dependency metadata inventory and per-file SHA256SUMS are separate from a complete linked-binary SBOM, signed release artifact and distribution rights review. Final release still requires a checksum of the uploaded archive itself and verified provenance.

## Defect and rollback

Do not overwrite a released asset or change a tag to fix a defect. Preserve affected version, exact checksums and evidence, document limitations and use a new qualified patch release or explicitly withdraw the affected asset. Users should retain the last qualified compatible package and their original scripts/designs. Runtime or CAD compatibility changes require a deliberate new acceptance checkpoint.

### Experimental WASM-only Windows developer preview candidate

The separate `experimental-wasm-preview` manifest is reserved for the exact Windows editor binary that passes the same-run public Runtime private geometry, owner publication and actual native-click GUI gates. It does not replace the ordinary Native/Assistant preview. The packager verifies the executable, embedded guest identity, locked inputs and report hashes, includes the reviewed Simple Box/CSG examples and existing notices/manuals, and uses the same SHA256SUMS inventory. Manual Windows acceptance and the full distribution audit remain open; no public release is authorized. The Native mode is not included in this candidate; explicitly select WASM (experimental).
