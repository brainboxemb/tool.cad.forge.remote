# Headless local control transport (#171)

Refs #165/#157. Move authenticated loopback JSON-RPC framing, schema admission, bounded queue and reply handling from the egui adapter into the application library. Inject an owner wake callback; current UI adapter still requests repaint and owner still dispatches the same semantic commands and grants. Preserve token checks, request/reply bounds, error codes, timeouts, disabled-by-default behavior, and no retry on uncertain outcomes. No new API or permission, native runtime or CAD behavior change.

Move the existing rejection test to the headless module. Add direct valid owner-dispatch and wake, schema/id rejection, full/disconnected queue, and owner error tests with synthetic channels, no GUI/CAD/provider. Retain the actual GUI/control protocol acceptance and qualify Linux mcp-ui; restore fast after evidence. No Windows GUI claim.

## Evidence

- Exact candidate `137ed17746aded9dc21cf927563438d7031a9222`: Linux [mcp-ui CI 47309082054](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47309082054) passed, including all four headless control tests, 113 core tests, six explicit protocol tests, 117 feature tests, eight desktop tests and actual GUI/control protocol acceptance. Existing separately gated tests remain separately gated. No Windows GUI claim.
