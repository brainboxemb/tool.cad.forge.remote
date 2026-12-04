# Packaged validation worker client (#134)

Depends on #136 owner-side validation service and runtime #59. Reuse the
existing supervised bounded process transport; do not introduce a second
child lifecycle implementation. A packaged build embeds the expected worker
identity in FORGE_REMOTE_VALIDATION_IDENTITY; compare runtime revision,
Forge step/revision and guest digest with the startup handshake before
sending authored source. Launch only the fixed sibling worker executable,
no shell/path discovery or native fallback. The build/package controller
must verify the worker executable digest before publication; an installed
executable is part of the same trusted application package.

One lazy serial peer, 90 second initial compilation limit, 40 second request
limit (syntax then isolated IR), bounded frames/total bytes and 256 requests
or eight minutes before recycling. On any protocol/launch error, discard
and latch unavailable rather than restart on every keystroke. Guest
diagnostics and resource unavailability are distinct, raw IR/log/paths are
not part of the transport contract. All calls occur inside ValidationService
worker; owner never waits. Tests exercise exact identity, strict reply
schema and a supervised protocol fixture. No worker packaging or UI/MCP
exposure in this slice; actual worker qualification is separately required.
