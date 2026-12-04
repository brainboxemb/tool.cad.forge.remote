# Rust compiler feature-cache lanes (#175)

Refs #173/#165. Consumer run [47308023027](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47308023027) restored exact full Rust-cache entries (749 MB Linux, 841 MB Windows) but compiled RustPython/egui/wgpu dependencies for ~88 s / ~162 s. The existing broad full lane combines native desktop and Assistant-enabled desktop feature graphs; ui combines plain UI and MCP. A plausible cause is a cache populated with different Cargo feature variants, not a missing Rust-cache hit.

Separate only the Rust-cache shared-key by the actual Cargo feature graph: core, runtime, ui-desktop-v1, ui-mcp-v1, full-native-v1, full (Assistant-only, retain known warm key). Identical platform-primary/secondary feature graphs share a lane; validation-cross and MCP UI share the same GUI dependency graph. Leave ordinary source/host cache keys, validation-worker exact cache identity, Cargo fingerprints, locked dependencies and test/profile/action selection unchanged. No Runtime repo change, and no caching of test results or package evidence. Remote's composite receives one additional plan output; no assumption that the independently maintained Runtime uses it.

Acceptance: test actual profile-to-lane mapping and unchanged input cache identity. Exercise actual consumer Linux/Windows qualification and inspect initial cache save followed by warm cache reuse on same PR graph, compare per-command compile and job duration with measured prior runs. Cold cache may initially cost more. Do not equate cache hit with a verified time saving. Preserve all CAD and GUI tests. Restore fast selection before merging.

## Initial cold qualification

Exact head `9c2f83c8014afef88d9bd04f6843b7151ef5d7f8`, [consumer 47312029911](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47312029911): Linux/Windows both passed all original native and applicable GUI cases. New full-native-v1 Rust cache absent on both platforms; ordinary input archives restored. Job wall times 322 s Linux / 404 s Windows, runtime compilation 132 s / 184 s; both saved new dependency caches. Cold runs alone are not evidence of speedup.

Earlier combined Assistant run [47290582256](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47290582256) restored precisely the same broad full keys as old native consumer, but runtime compile was only 4.73 s Linux / 30.79 s Windows. Therefore retain the existing full key exclusively for Assistant (the most common integrated build), instead of forcing an unnecessary cold cache. Native-only still uses the new exact lane; warm consumer comparison is unchanged. Reconcile #174 measurement/discovery fix before repeating consumer. No source, lock, input-cache policy or geometry change.

## Warm qualification and measured comparison

Exact head `1e92811dba4270378c111cbb6d637a6ac1b78932`, [consumer 47313322495](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47313322495), Linux job 144974044176 and Windows job 144974044151: both green. Exact new Rust cache restored (697 MB Linux / 797 MB Windows). All applicable real native and desktop gates retained.

| Observation | Linux | Windows |
| --- | ---: | ---: |
| Prior broad-cache consumer job | 274 s | 421 s |
| New lane cold consumer job | 322 s | 404 s |
| New lane warm consumer job | 228 s | 296 s |
| Prior broad-cache runtime cargo test compile | 88 s | 162 s |
| New lane warm runtime cargo test compile | 9.01 s | 35.35 s |

Observed warm job reduction against broad-cache baseline: 46 s / 125 s (about 17% / 30%). Actual runner variation and PR-ref cache scope apply; this is not a guaranteed wall-clock reduction or an integrated Assistant measurement. Keep the known Assistant lane `full` and unchanged source/host/worker keys. The final reconciliation onto #115 restores fast and runs the corrected documentation inventory and core/stub checks. No change to CAD test selection or Runtime repository.
