# Change 0198 — Windows ACP fixture readiness budget

Refs #198/#193/#179. Actual [47330168468 Windows job 145031592307](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47330168468/job/145031592307) failed after 15s waiting for Node fixture readiness while the connection was still Initializing; native CAD, other ACP chat and Job Object tests passed. This does not establish a product fault or guaranteed transient failure. Production permits 30s for each initialize/session handshake. Test-only readiness budget derives from those two phases plus 5s scheduling margin, still rejects Phase::Failed immediately and still checks actual prompt/model/stream/cancel/disconnect/process cleanup. Subsequent 15s waits and 5s cleanup checks unchanged. No production timeout, permission, retry, dependency, lock or Runtime change. Actual mcp-cross (Linux UI, Windows Python/Node/Job Object) then final fast and integrated dev required. The exact failed original job was separately retried without source changes.

## Qualification

Exact head `0961f2159b5c41ca6d6a44c625826748522b6ab6`, [47332212542](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47332212542) passed actual Linux MCP UI and Windows Python chat, Node adapter, four Job Object cases and native window checks. qualify (windows-latest): 193s; verify (ubuntu-latest): 187s. Restore fast. Original production handshake/cancel/cleanup budgets unchanged; no claim that every external provider is qualified.

Reconciled with accepted Cargo workspace #188 and dependency-license inventory #192; preserve the qualified fixture-only source changes, select fast, and require the new final gate before integration.
