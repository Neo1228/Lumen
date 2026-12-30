# Deep links and sharing

Lumen routes `lumen://` deep links through the running window (`open.link`) or launch arguments. Links never install, connect or import anything by themselves: a page or picker opens and the user confirms any action.

## Routes

| Link | Effect |
| --- | --- |
| `lumen://settings` or `lumen://settings/<pane>` | Open Settings on the requested pane slug (`general`, `appearance`, `notifications`, `shortcuts`, `privacy`, `account`, `agent`, `accounts`, `bots`, `voice`, `projects`, `repository`, `git`, `tasks`, `editor`, `terminal`, `integrations`, `mcp`, `plugins`, `browser`, `remote`, `mobile`, `advanced`, `about`; older slugs such as `usage`, `sharing`, `skills`, `automations` and `experimental` still resolve) |
| `lumen://plugins/<publisher.name>[?catalog=official\|community\|<https URL>]` | Open Plugins, fill the plugin search and source fields |
| `lumen://bot/<id>[?botItem=<n>]` | Open a bot/bot item in the Bots pane |
| `lumen://bot/access-request?t=<token>` | Open Bots, where access requests are reviewed |
| `lumen://<github\|linear>/link?t=<token>` | Open Settings -> Integrations, where you finish connecting |
| `lumen://skills/share/<id>` / `lumen://bots/share/<id>` | Open Skills or Bots; the link carries no files, so import the shared bundle there |

Lumen checks the shape of a link token and does not keep or redeem it. Unknown routes or malformed parameters exit with code 2 on a cold CLI launch and are ignored by a running window.

## Sharing pane

Settings -> Sharing (also reachable from the sidebar/CLI share commands) publishes redacted `.lumenshare` bundles, companion links, GitHub secret gists, and SigV4 S3 uploads. Published links stay active until revoked; the pane lists active links with copy and revoke actions. Bundle contents are redacted before writing; review the preview before publishing.

## CLI and docs

`lumen "lumen://settings/sharing"` opens the pane; `lumen open <path>` and `lumen file open` handle paths separately. See [CLI reference](../reference/cli.md#opening-paths-and-urls), [Settings](settings.md), [Plugins](plugins.md), [Bots](bots.md), and [Remote, serve, and companion](remote-companion.md).
