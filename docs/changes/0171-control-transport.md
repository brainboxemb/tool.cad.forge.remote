# Headless local control transport (#171)

Refs #165/#157. Move authenticated loopback JSON-RPC framing, schema admission, bounded queue and reply handling from the egui adapter into the application library. Inject an owner wake callback; current UI adapter still requests repaint and owner still dispatches the same semantic commands and grants. Preserve token checks, request/reply bounds, error codes, timeouts, disabled-by-default behavior, and no retry on uncertain outcomes. No new API or permission, native runtime or CAD behavior change.

Move the existing rejection test to the headless module. Add direct valid owner-dispatch and wake, schema/id rejection, full/disconnected queue, and owner error tests with synthetic channels, no GUI/CAD/provider. Retain the actual GUI/control protocol acceptance and qualify Linux mcp-ui; restore fast after evidence. No Windows GUI claim.
