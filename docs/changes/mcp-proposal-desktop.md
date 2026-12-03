# Optional MCP desktop source proposal review (#43)

Refs #11/#39/#41. Existing default-disabled local listener and read-only modes retained. Opt-in exact source grant adds editor_propose only when the user explicitly selects one-shot proposal permission. Same bounded bridge and HTTP admission; no remote approval, save or run. Proposal only stages text; actual local review displays current and proposed replacement, dirty warning, reject or Apply without running. Owner consumes/revokes grant and closes listener before the existing SetSource dispatcher applies. Changes to source/tab/dirty state, busy/close or expiration revoke access. No source or credential payload in control status.

Accepted AI-originated live tabs cannot build; subsequent local edits and save retain that origin, and reopening an AI-saved path in the same session also retains it. Other tabs unaffected. Source provenance does not survive process restart or arbitrary external copy/rename; local files remain trusted-only and no sandbox claim. No trust override or MCP execution in this milestone. Actual Linux GUI/HTTP qualification must preserve all existing read-only/parser and close regressions, and add proposal staging/denial/reject/apply/other-tab/stale tests. Core Workspace tests exercise live/session path Run guard. No new preview or runtime pin.

Candidate until full mcp-ui gate passes.
