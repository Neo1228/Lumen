# MCP client metadata document

Lumen signs in to an MCP server with a Client ID Metadata Document when the server says it accepts
one. The document below is not published yet, so Lumen registers dynamically instead.

Host it on the project website by saving the JSON as `website/public/oauth/client-metadata.json`,
which the site serves at `https://neo1228.github.io/Lumen/oauth/client-metadata.json` over HTTPS
with status 200, no redirect and a JSON content type. `client_id` must equal the address it is
served from, character for character, so change both if the site moves. When the page answers, set
`CLIENT_METADATA_URL` in `crates/lumen-bots/src/tool_oauth.rs` to that address. The redirect
address has no port because Lumen listens on a free one each time, and an authorization server must
accept any port on a loopback address.

```json
{
  "client_id": "https://neo1228.github.io/Lumen/oauth/client-metadata.json",
  "client_name": "Lumen",
  "client_uri": "https://neo1228.github.io/Lumen/",
  "redirect_uris": ["http://127.0.0.1/callback"],
  "grant_types": ["authorization_code", "refresh_token"],
  "response_types": ["code"],
  "application_type": "native",
  "token_endpoint_auth_method": "none"
}
```
