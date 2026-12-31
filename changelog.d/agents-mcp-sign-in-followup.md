section: Fixed
- An approval you give while an agent works no longer hides a change the agent made to the same protected file. The change is asked about, and refusing it puts back the file as you last left it.
- A stored MCP sign-in that leads to addresses nobody approved is no longer used. Settings says why and offers to sign in again.
- MCP sign-in also asks when a server on a shared host names the sign-in of the whole host, or an address with another query than its own.
- MCP sign-in refuses more misleading addresses: hidden `..` in the path, and parameters such as `prompt` or `audience`.
- A stray request to the address that waits for the browser no longer ends a sign-in.
