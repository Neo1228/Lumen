section: Security

- MCP tools are pinned when first seen. A tool whose name, description or input schema changes is switched off until you read the difference in Settings → MCP servers and approve it.
- Tools that would share a name are no longer numbered by server order: each gets a suffix of its own, and a call to the shared name is refused.
- When MCP tool definitions are large, the built-in agent sends a `tool_search` tool and loads the others on demand. You can turn this off.
- Settings shows each server's tool count, token cost and last call, and flags `npx` and `uvx` commands without an exact version.
- Batched JSON-RPC messages (MCP 2025-03-26) are now read by the client and answered by the orchestration server.
