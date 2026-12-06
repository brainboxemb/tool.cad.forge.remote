# Third-party source attribution

Original Forge CAD Remote contributions are licensed under MIT (see LICENSE).
Third-party material retains its applicable copyright and license; this notice
does not relicense dependencies or separately maintained projects.

## SolidCraft

Copyright (c) 2026 SolidCraft contributors.
Upstream: https://github.com/tangency-labs/solidcraft

MIT option of the upstream MIT OR Apache-2.0 license; original text retained
in LICENSES/solidcraft-MIT.txt.

- src/assistant/wire.rs: ACP message helpers and configuration parser adapted
  from crates/ui-egui/src/agent_chat/acp.rs at 30cb37341da7f449eaa1e6c42f7ba6585467d1c7.
- src/assistant/discovery.rs: adapter names and installation lookup patterns
  adapted from crates/ui-egui/src/agent_chat/discover.rs at the same revision.
- Assistant architecture, scripted peer and Linux process-group tests are
  inspired by the upstream agent_chat modules and acp_test_agent example.
- src/theme.rs and its history: earlier semantic palette referenced
  crates/theme/src/palettes.rs at v0.53.0. Preserve this attribution even if
  colors are subsequently replaced.

Upstream NOTICE and LICENSE-BRAND at the cited revisions distinguish open
source UI code, themes and design tokens from restricted brand material.
No permission to use SolidCraft's protected branding or interface icon artwork
in Forge Remote is asserted. SolidCraft is named only to describe compatibility.

## Other dependencies

The Rust dependency graph and embedded runtime/Forge inventory retain their
own licenses. This source attribution is not a complete binary distribution
license inventory; that audit remains required before a qualified release.

### Windows Assistant process ownership

`subc-jobobject` 0.2.4 (MIT), upstream https://github.com/cortexkit/subconscious/tree/subc-jobobject-v0.2.4/crates/subc-jobobject. The license from the upstream tag is retained in LICENSES/subc-jobobject-MIT.txt. This dependency is enabled for Windows incoming-mcp builds only.

## Pinned shared Runtime notices

Portable packages include the exact committed Runtime license, RustPython MIT,
Python PSF license and CBPF source-status record under LICENSES/runtime. The
package manifest binds their hashes to the actual Runtime and CBPF revisions.
These files are not a complete dependency distribution audit or a grant of
rights for CBPF. See the included source-status record and release policy.

## Malachite and default egui fonts

The S103 locked metadata includes Malachite 0.12.0 (LGPL-3.0-only) in the
native/Assistant and validation guest graphs, and egui default fonts 0.37.0
with their separate font licenses. Preserve the upstream GPL/LGPL texts and
font attribution/license texts in LICENSES/malachite-0.12.0 and
LICENSES/egui-0.37.0; see LICENSES/upstream-notices.md for exact Git provenance.
These are additional attribution files, not a complete license or source/relink
compliance determination. Review the actual distributed dependency graph.
