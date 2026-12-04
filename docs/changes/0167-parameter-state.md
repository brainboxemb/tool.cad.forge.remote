# Parameter observation state (#167)

Refs #165/#157. Move confirmed user rows, full observed table and revision-bound draft out of Editor into a headless application module. Execution still owns the CAD connection, pending operation, immutable snapshot and permission/identity checks; presentation still owns filter/widgets and scheduling. Existing UI/control JSON fields unchanged. Commit the projected observations only after Execution accepts the reply, unlike the former pre-completion assignment. Clear all parameter state on failed or unexpected reply, connection change and worker loss; never create an editable draft without verified binding and valid rows. This intentional fail-closed change prevents displaying unaccepted observations. No changes to native backend, modeling API, runtime pin, dependency, CAD publication, AI-origin guard or geometry fixtures.

Tests: direct headless accepted build, named/feature row projection, same/changed revision refresh, wrong document, error/unexpected reply, clear/revert and malformed draft denial. Qualify actual consumer geometry/desktop and existing MCP UI tests, restore fast. No Windows GUI/manual claim.

## Evidence

Exact head `362961a0d0484ae5d0cd8267bb29cd9c58dcd1fb`, [consumer 47308023027](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47308023027) passed Linux (144955993144, artifact 15828155553) and Windows (144955993503, artifact 15828476759). All four new direct parameter-state cases passed in core and runtime configurations; 113/110 core, 119/116 runtime-feature and six desktop units per platform; six Linux and five Windows explicit stub tests. Real native geometry and Linux desktop acceptance green. Reconcile documentation-only #170 without changing qualified product source; select mcp-ui for complementary actual control/Assistant GUI acceptance. Windows GUI/manual acceptance separate.

- Complementary Linux MCP UI [47309382035](https://github.com/brainboxemb/tool.cad.forge.remote/actions/runs/47309382035) passed on `02f84189`. Reconcile #172 (independent control adapter) and restore fast; unchanged qualified parameter implementation.
