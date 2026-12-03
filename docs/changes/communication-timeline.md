# Structured Communication timeline (#89)

Refs #66. Retain the same bounded live ring and outgoing MCP connection; record logical session and actual request ID with elapsed time, TX attempt, RX result or uncertain outcome, and duration. No raw payloads or credentials, no claim of actual packet capture. Native child returns legacy summary notes at completion, explicitly marked buffered; no false request IDs or RX assertions for those. Copy communication retains compatible text. Show ring-loss count and actual Linux pointer screenshot. Existing delayed peer must show pending TX row then matching result; core bounds and uncertain-outcome assertions. No runtime pin or preview.

Initial Linux UI gate 47118535675 failed at core compile: two explicit test peers lacked the new link scope argument. Fixed both call sites; reconcile disjoint #88 and rerun. No qualification claim until green.
