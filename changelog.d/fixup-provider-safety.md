section: Fixed

- Dictation sends each API key only to its own provider's host; other endpoints get no key.
- Accept edits asks before commands and MCP tools on the built-in agent.
- Approve covers one action for external agents; only "always" covers the rest of the turn.
- Declining part of a change that is too large to preview now declines all of it.
- Agent file writes and the todo list no longer follow links out of the workspace.
- Anthropic tool turns keep the reply text in history.
- A stuck MCP server or agent process no longer hangs a turn.
