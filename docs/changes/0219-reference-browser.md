# Change 0219 — Human-facing Forge API reference

Refs #219/#134/#132/#119. Help > Forge API reference opens a read-only searchable browser using existing exact version-bound Assistant index/lookup. Headless catalog and filter, exact operation IDs (ambiguity resolved by selection), geometry types, signatures, descriptions, parameters, examples, clipboard only. Show matched/snapshot-only/mismatch status; do not offer mismatched entries. No network, file, new permissions, source mutation or execution. UI state belongs to this window only. Actual Linux desktop control fixture searches Box, selects exact ID, copies signature and proves source unchanged. Cross-platform consumer and final fast; no lock/pin change.

## Actual acceptance

Consumer run 47366569062 passed Linux and Windows. Linux exercised the real Help menu, version-matched catalog, search for Box, selected exact operation, copied its signature to the system clipboard, captured the browser, and proved editor source unchanged. Restore ordinary fast selection before integration.
