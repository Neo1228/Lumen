section: Added

- MCP servers of protocol revision 2026-07-28 work: input requests and tasks that need input appear as cards in the attention queue. Lumen's own MCP servers (`lumen mcp serve`, `lumen mcp tools` and `lumen orchestrate`) speak the revision too. Older revisions work as before.
- MCP browser sign-in follows the revision's authorization rules: the redirect must come from the authorization server it was sent to, and a stored sign-in is dropped when a server changes its authorization server.
- The agent catalog can browse the public ACP registry and add an agent from it, showing the command first and applying the administrator's provider list.
- An agent program that changed since it was first started is not run until you allow it, with its path, versions and SHA-256 hashes.
