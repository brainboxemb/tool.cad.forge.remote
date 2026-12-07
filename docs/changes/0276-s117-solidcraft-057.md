# Change 0276 — Integrated CBPF S117 and SolidCraft 0.57.0 preview

Refs #276, Runtime #179/#180, CBPF #611/#614. Preserve the exact qualified S110/0.54.1 preview and its independent evidence. S116 was rejected by the embedded Runtime; S117 is accepted upstream at ff4778db8c7898c5bb766b2ff242d473e50cf3be, tree 696776928fed0e46a848f2fd16cca6c1d962e92b, original build source 230e01352ee5bb603ff06154f0e02edd60b2a18f. Runtime candidate 8677ed2e, run 47831278372, is not yet a qualified MAIN revision. Do not repin Remote until the exact independently qualified MAIN revision exists.

## Reviewed scope and dependency preparation

- Same 160-operation/9-type generated S117 modeling contract and five-gate manifest from the accepted build/dev, with immutable build/source provenance.
- Exact official SolidCraft 0.57.0 archives/checksums; check actual bytes before launching native code. No new CAD or WASM permissions. Linux font directory authorization stays with the trusted native host; no broad grants to guest or private stage.
- Compare exact selected native command input/output schemas at the qualified tool.cad.reference commit ccc943d1c0678ccd9431bc8f00ee84a6b420b40e. Preserve existing grant variants and historical geometry/parameter/callback oracles. Six reviewed commands including CSG-only fixtures:

| Command | 0.57.0 blob | Bytes | Change |
| --- | --- | ---: | --- |
| solid.box | e10ee913d1286739c2d7809e40e2a7a369446d71 | 11939 | Optional all_bodies_touched input; component/note output |
| solid.sphere | 59dd206624bd6d90b8278c92173f921c19c3b1ee | 10675 | Same |
| inspect.measure | ccb89586a9bd751564db27014188ad2e59d6c2da | 32728 | UI state only |
| parameters.add | 4f1ffdfe544366944e7dd2610e8b94e502733484 | 5769 | Text-expression description, UI state |
| solid.cylinder | d43c3d2c2ac2b917ba395720add54781aa1aba48 | 14942 | Same as box |
| solid.combine | 3f255e860c1b02e6281cbaf47aa9a20e3b7f6f25 | 57331 | Optional note output, UI state |

All six add UI state metadata. Do not admit all_bodies_touched, even false; require explicitly owned targets as before. Initial focused Rust regression uses both literal and actual CSG fixture manifests, tests the existing allowed explicit target and rejects added/replacing implicit selector. No production behavior changes in this preparation commit; tests still require CI.

## Legacy qualification dependency (discovered during preparation)

Runtime's compatibility-only NamedTransaction is hard-bound to its 0.54.1 version, registry and manifest; Remote's legacy real named/publication fixture and verify_named_reference still require that old identity. Current product uses public generic Runtime plus consumer-owned NamedStage; it already checks live exact selected schemas and backend version. Merely changing Remote metadata would fail the legacy gate. Keep upstream historical synthetic compatibility evidence; separate a qualified compatibility solution from product policy. Do not lie about backend identity, add new CAD policy to generic Runtime, or delete/relax existing fault, publication, ownership and recovery witnesses. Decide exact migration of the legacy real test route after reviewing how to preserve its independent injected-fault and owner witnesses. The CSG fixture has two further version-bound schemas; do not silently relabel old blobs. Review existing bounded schema-frame totals against the new exact sizes; no guest transport enlargement.

## Acceptance

- Repin qualified Runtime MAIN and both consumer lock/manifests together; check only the intentional dependency identity changed. Preserve ABI 3, guest resource budgets and existing permissions.
- Acquire exact upstream generated API and selected command schema bytes, validate every identity, strict live schema and unchanged policy variants.
- Full integrated-preview Linux/Windows (native, Assistant, validation, private WASM, actual publication, actual project GUI). Retain independent geometry oracles and fault/denial witnesses. Build same application executable for each platform's gates and portable package. Verify artifact and per-file hashes; manual Windows acceptance remains separate. No public release.

## Native host preparation

Exact six selected describe blobs and original capture metadata are now in Remote, with byte-for-byte unchanged grant variants/effects. Verify source capture provenance directly in Remote rather than comparing to Runtime's historic 0.54.1 manifest. Official archive digest pins updated; no runtime pin changed yet. Run `staging-host-cross` first (Linux/Windows actual native CAD, no guest or publication). The existing historical real named WASM qualification still requires migration to the public generic Runtime before the full integrated-preview gate; do not merge this intermediate branch. Schema data and capture source bytes are checked by Git blob identity, and the historical fixture models, construction commands and geometry oracles are untouched.

## Generic actual named qualification migration

Keep all eleven named case IDs and nine owner/publication cases. Actual authored named and publication cases now use the same public generic Runtime as the product; historical upstream typed fixed/dynamic and synthetic named policy tests remain unchanged. Actual fault cases inject explicit typed consumer failures after observing real native callbacks (or before I/O for peer failure); malformed JSON is rejected by the parser, not passed as an impossible malformed typed Value. A separate actual native adapter regression injects the three corruptions after a real reply but before acceptance, through the same private exchange seam, checks error latch and cleanup, and records actual replies. No production fault flag, policy extension or backend-identity spoof. Native call counts and independent geometry/ownership/rollback oracles remain; generic dispatch counts for denied commands differ because admission is now consumer-owned. Full integrated CI still required; this is not a qualified replacement yet.

## Actual native host checkpoint

Exact head 94a78005, run 47837039336 passed Linux and Windows on official checksum-qualified SolidCraft 0.57.0. Linux six and Windows seven actual staging adapter cases (including CSG, parameter recompute and new native reply-fault injection) passed; fast Rust suites remained green. Initial two runs stopped before host tests (definition order, then Ruff formatting); both corrected without changing gates. The active runtime pin remains qualified S110. Run the existing Linux `wasm-cad` profile as a separate generic named/publication migration witness while S117 permanent Runtime DEV/MAIN qualification proceeds. The final S117 integrated-preview gate is still mandatory and will use the exact qualified MAIN pin.

## Generated reference acquisition

Exact original build/dev `c2a242acf16953a1a7e0c7282caf523398bc0222` binds build source 230e0135 to the accepted S117 root tree. Copied actual `step0117/docs/modeling.json` and `step0117/manifest.json` as Git blobs without reserialization; readback SHA identities match 7de7761d2957217602c80d82fe8e1981c4167b89 and dd03e5d3131ea07f7220534d48af83a511c0a16c. All 157 prior operation IDs remain; three new exact lookups (`components.set`, `body.set`, `body.feature-suppress-when`) bring total to 160, nine geometry types, eleven categories. All four grant manifest blobs and their six schemas receive an independent fast identity witness. No product claim for newly documented operations.

## Qualified Runtime MAIN

Runtime PR #180 merged on DEV at 8c4a5dbe0d9db2ba380dacc295584039f7ba9de0. Permanent DEV run 47837100055 passed Linux and Windows; promotion #181 run 47838977321 reused that exact qualified tree. MAIN merge 09179e826d81de5a29ed687a77e02e8385f6ce8a has identical tree 17589336a27868f8a9ee79cd55f1742f44611490. Runtime Cargo.lock Git blob unchanged. Repin both consumer manifests and locks and CI together; no other lock identities change. Full integrated-preview remains mandatory.

Linux text limitation: S117 upstream managed native host explicitly grants the trusted font directory. Remote's separate native launch path remains workspace-only, and its actual qualification inventory does not include Text2D. No claim of Remote text/font qualification, and no expanded guest permission. Address any additional native-only font grant with a separate real text/reopen witness; do not broaden WASM policy.

## Generic actual WASM migration acceptance

Linux run 47838140658 at exact S110 interim head afd5e40f passed with official SolidCraft 0.57.0: all 44 private cases (including 11 named cases and 7 generic cases), 9 actual owner/publication cases, and the existing actual editor path. Evidence artifact 16069237671. This validates the replacement of the legacy named qualification interface, not the new S117 dependency pin. Final integrated-preview uses qualified Runtime MAIN 09179e82 and requires both platforms. Text2D separate follow-up #278.

## SolidCraft 0.57 consecutive publication scope correction

Final S117 run 47841514120 Linux reached actual desktop E2E; S117 shared fixed/dynamic guests, core and desktop unit tests, native headless CAD and first native desktop Run passed. Second native Run failed with actual SolidCraft `the active design is outside the folders this caller may use` (native_control.py:1058). The shared publisher used its newly generated stage-only folder to query document.revision on the previously published active file, which belongs to a different stage. The ordinary trusted desktop observation route already succeeds before native staging. Separate the final binding observation from the scoped publication: existing trusted desktop read session checks exact document ID/revision immediately before open; verified WASM checks exact desktop version/commit in both sessions, byte identity and live owner/deadline. The publisher still grants only the new stage, opens only the exact generated file in a new tab, and observes only the resulting file. No previous-design directory or guest grant added, no retry and no mutation by the observer. The existing external check/open boundary remains non-atomic (SolidCraft provides no compare-and-open here); do not claim atomicity. Extend the existing stdio witness for denied scoped revision and successful/stale trusted observation; retain actual consecutive native Run, parameter edit, stale owner/publication and successive editor project cases. Full integrated Linux/Windows qualification still required. Windows result for the previous candidate pending at preparation.

Strengthen the existing second native Run fixture: exact new active token, original sentinel and first generated tab both still open, and the first generated file remains byte-identical after the second publication. Evidence 16071097998 verifies original failed run's 24/24 headless native geometries, API and both shared guest builds. Upstream SolidCraft v0.57.0 `crates/io/src/vfs.rs` PathScope documents follow-open-design only for bridged sessions with no explicit allow-path folders (#26031).

Strengthen the existing actual editor project/unsaved-helper cases on both platforms: run the second model from the first generated active tab using its already connected exact revision (no sentinel reset or manual reconnect). Verify both generated tabs and original sentinel remain; independently reactivate and measure the first project again. No additional grant, case removal or changed geometric expectations (600/900 mm³).

## Cold Windows qualification budget

Previous run 47841514120 Windows reached its 40-minute job limit after all 44 actual private WASM CAD cases, all 24 native cases, all 10 validation cases, Windows Assistant process gate and five desktop owner-denial cases. Evidence artifact 16074290075 ZIP SHA-256 4b09ee446b8ace2c9a4d8731d05839f6368bd46fa44fe5b34ba303ca7bd99064, CRC and exact S117/Runtime/binary identity independently checked; no complete desktop publication or package pass. The previous qualified S110 Windows job took ~32m35s. This cold S117 job missed the Rust dependency cache and spent 652.234s on validation preparation, 264.734s on WASM preparation and 447.062s on runtime-unit, together 1364.030s before product-level CAD and GUI tests. Native geometry was 236.000s (24 cases, two workers). First corrected head 9ef59652 run 47855514400 failed both platforms at two Ruff formatting lines before compiling. Apply exact Ruff diff. Increase only the outer Windows integrated-preview-win job budget to 60 minutes to permit a cold full gate; keep every other job budget and every CAD/guest/owner deadline unchanged. This is not a speed improvement, and does not alter required tests or cache success policy. Track measured cache and build duplication optimization separately (#151/#16/#13). Restore a tighter budget based on qualified timings after that work.
