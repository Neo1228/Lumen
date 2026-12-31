section: Fixed
- When an MCP server crashes, the message now includes what the server last wrote to its error output even if that arrived after its output stream closed. Before, the reason was sometimes missing.
