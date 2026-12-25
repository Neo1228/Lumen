section: Changed

- The built-in agent sends much less per request: only the tools a turn can use, long files one page at a time, the start and end of long command output (with the full text saved for reading), and old tool results cleared during long tool loops.
- With an Anthropic key the prompt cache mark follows the tool loop, and rate limits are retried.
- Compaction keeps earlier messages in the chat; only what is sent to the model starts at the summary.
- Commit messages are drafted outside the chat, without its history.
- Images returned by MCP tools reach the built-in agent.
- "Always allow" for an exact command in one project; `/approvals rules` lists them and `/approvals forget N` removes one. Risky commands are always asked about.
