section: Fixed
- MCP sign-in refuses a server whose metadata names another server, so a token issued for one server is never stored for or sent to another. A sign-in that an earlier version stored that way is dropped.
- MCP sign-in requires the authorization server to name itself in the redirect when its sign-in page, token or registration address is on another host. A server that does not is refused.
- MCP sign-in no longer follows redirects with a token or a registration, checks every redirect of a metadata document, and refuses to be sent to private or local addresses by a server that is not local itself.
- MCP sign-in opens the browser on Windows, and says so at once when no browser could be started.
- Cancelling an MCP sign-in while the token is fetched no longer keeps the token.
- Error texts of sign-in servers are shown short, on one line and with hidden characters visible.
