section: Added

- MCP servers of protocol revision 2026-07-28 work: input requests and tasks that need input appear as cards in the attention queue, and `lumen orchestrate`'s MCP server speaks the revision too. Older revisions work as before.
- The agent catalog can browse the public ACP registry and add an agent from it, showing the command first and applying the administrator's provider list.
- An agent program that changed since it was first started is not run until you allow it, with its path, versions and SHA-256 hashes.
