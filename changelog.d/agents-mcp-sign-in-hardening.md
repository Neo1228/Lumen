section: Fixed
- MCP sign-in refuses a server whose metadata names another server, so a token issued for one server is never stored for or sent to another. A sign-in that an earlier version stored that way is dropped.
- MCP sign-in asks before the browser opens when it uses addresses that are not the server's own. The question lists each address with what it is for and says which server gets the access token. The answer is remembered until an address changes, and an agent cannot give it.
- MCP sign-in refuses a redirect that repeats a parameter, and a server whose sign-in addresses already hold one.
- MCP sign-in behind a SOCKS proxy that does not look names up itself connects only to the addresses that were checked.
- MCP sign-in no longer follows redirects with a token or a registration, checks every redirect of a metadata document, and refuses to be sent to private or local addresses by a server that is not local itself.
- MCP sign-in opens the browser on Windows, and says so at once when no browser could be started.
- Cancelling an MCP sign-in while the token is fetched no longer keeps the token.
- Error texts of sign-in servers are shown short, on one line and with hidden characters visible.
