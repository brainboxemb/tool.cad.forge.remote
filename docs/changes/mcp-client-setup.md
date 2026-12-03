# External MCP client setup (#87)

Maintainer clarification: one existing MCP server, optional ACP Assistant client UI. Rename the external menu/window while preserving stable control IDs. Provide config templates from vendor docs with environment-reference only and explicit separate token copy. No configuration edits, new listener, grants or launch. Test real clipboard and existing authorization/revocation. Actual client interoperability remains separate. No preview.

2026-12-03 — #87 exact head 82c170c0662a81bc62ca02d964875b15addf5559 Linux mcp-ui 47117546044 job 144292476426 PASS: 27 controller, 69 core, six explicit stdio, four GUI units and all real MCP GUI/HTTP scenarios. Clipboard assertions verify Codex TOML and Claude JSON are exact and contain no token, separate token matches active grant, and permission/revocation remains unchanged. Evidence 15726784489. No actual third-party CLI, Windows GUI or preview qualification. Restore fast; no additional agent framework.
