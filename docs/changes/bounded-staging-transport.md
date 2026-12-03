# Bounded staging transport design (#49)

## Current defect and trust boundary

The trusted native Session in src/mcp.rs starts its response deadline after a blocking stdin write and uses BufRead::lines(), which allocates an entire line before checking size. Do not reuse it as a sandbox callback transport without qualification. The existing trusted native workflow remains unchanged.

The future adapter owns an isolated CAD process, allowed workspace and exact commands. A guest receives neither process arguments, raw MCP access, executable/path selection, nor desktop credentials. The shared runtime policy separately admits only literal Box/new and inspect.measure, in order, and latches every callback refusal. Process/transport failure also latches the transaction and prevents publication. Guest success never overrides a failed host transaction.

## First implementation slice

A test-only direct-child byte transport prototype, not a production Session. Use a single owner of Child, dedicated pipe writer and capped incremental stdout/stderr readers, bounded queues and an absolute exchange deadline beginning before enqueueing the write. Check writer completion and reply within that same deadline. Count frame bytes including line delimiters and bound request count, cumulative input/output, frame length/count, and stderr bytes. Reject empty, partial EOF and non-UTF-8 frames. One LF terminates a frame; an optional preceding CR is removed for Windows line endings. Refuse embedded CR/LF in outgoing raw frames.

A sticky failure is shared by the owner and readers. Any timeout, overflow, unexpected queued response, writer failure or truncated frame stops further exchanges. Close writer admission, terminate the owned child, poll try_wait with bounded cleanup, and join pipe threads only after they have finished. If cleanup cannot be confirmed, quarantine further prototype launches. No blocking wait or unbounded join in the deadline path. Stderr is counted/drained without retaining potentially sensitive data. This stage uses only fixed Python fake processes and does not parse MCP JSON or claim a CAD result.

## Explicit non-goals and remaining review

Rust std process handles alone do not provide a universal process-tree/OS security boundary. A direct-child kill cannot guarantee termination of descendants or inherited pipe handles. The fixed peer is known not to spawn children. Before a real CAD adapter is approved, establish platform-specific process-tree containment/termination, child environment and handle inheritance policy, startup/handshake budgets and bounded strict JSON-RPC parsing including duplicate keys, request IDs, unsolicited notifications and tool error normalization. The guest must not choose these limits. Measure the actual SolidCraft bootstrap/tool-list and measurement payload sizes independently rather than silently increasing callback limits. No permission is granted by this prototype.

After transport qualification, real stage must be a fresh isolated session. Save only to a host-owned unique path, close and independently reopen that exact file, measure body identity/bounds/volume, verify current desktop binding immediately before one-shot publication, and never retry an unknown open outcome. No production publication or sandbox claim in this PR.

## Acceptance

Fast core framing tests and explicit Linux stdio fixture tests: successful two-request exchange and clean shutdown; blocked stdin with a test-only request larger than pipe capacity (prove write timeout, not only read timeout); delayed reply; oversized and unterminated stdout; invalid UTF-8; cumulative quota; duplicate/unexpected frame; stderr pressure; child exit. Every negative test must verify no subsequent exchange is admitted and direct child reaped, threads finished. Fresh independent child recovers. Normal native transport, dependencies, qualified runtime pin and preview remain untouched. Windows process behavior and actual CAD are separate milestones.

Initial fast gate 47086890652 passed 23 controller, 48 core and three explicit stdio tests. Review found that an asynchronous reader failure before the first exchange returned the latch without immediate cleanup. Correct it and add a deterministic pre-exchange oversized-frame test; rerun. No product integration.

2026-12-03 — #49 direct-child test-only byte transport feasibility PASSED Linux fast 47087495842, job 144187382918, exact head aa73ee0ee77daf474777bff2760bd34d98c4d92c. 23 controller, 48 core and three explicit stdio tests; the new stdio test exercises 12 fixed child scenarios including blocked stdin, delayed reply, oversized/truncated/invalid frames, total/stderr bounds, child EOF, duplicate, early reader failure and recovery, each with child reap and worker joins. The prototype is cfg(test) only and does not parse MCP, launch CAD, contain process trees or authorize publication. Keep #49 open for actual bounded protocol and platform containment. No lock/runtime pin or preview change.
