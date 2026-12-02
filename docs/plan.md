# Development plan

Native-first Forge CAD Remote; Plugin mode deferred.

| Stage | Gate | Scope |
|---|---|---|
| 0001A | fast | Build controller, command catalogue, document state, file guards and deterministic MCP peer. |
| 0001B | ui | Actual native editor, local control, file round-trip and screenshots; no RustPython or CAD host. |
| 0001C | runtime | Embedded RustPython and frozen Forge; compile trusted model source in memory. |
| 0001D | native | Native worker on Linux; independently reopen generated .sc and measure geometry. |
| 0001E | full | Actual shipped desktop binary and running SolidCraft; connect, build, invalid input, retained design. |
| 0001F | qualify | Linux full green first; Windows/macOS binary compile and native geometry; real GUI on those OS remains separate. |

0001A passed on Linux (run 46890570474, 5 controller tests, 9 core units and 2 stdio integration tests). The resolved Cargo.lock is committed. Verify the final locked fast run, then progress through the separate runtime and UI gates. Only the last is a cross-platform checkpoint.
