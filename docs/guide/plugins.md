# Plugins (format 2)

Lumen plugins are native: no web view, no scripting host inside the app. A plugin is a folder with `lumen-plugin.json` (or `lumen-plugin.toml`).

## Execution profiles

| Profile | What it may do |
| --- | --- |
| `data` | Themes, terminal themes, language packs. Nothing runs, no consent needed. |
| `declarative` | Commands, shortcuts, quick commands, settings, static panels and pages, status bar items, skills, context-menu items, terminal profiles, agent entries. |
| `mcp` | Everything above plus MCP servers that agents may start. |
| `command` | A child process speaking JSON-RPC 2.0 over stdio (one message per line): host API, events, hooks, live UI. |

The 17 contribution points are `commands`, `keybindings`, `themes`, `terminalThemes`, `terminalProfiles`, `quickCommands`, `agents`, `mcpServers`, `settings`, `panels`, `pages`, `statusBarItems`, `skills`, `contextMenus`, `languagePacks`, `hooks`, `events`. Each has a minimum profile; the validator rejects anything above the declared one.

## Consent, capabilities and audit

Every plugin except `data` needs your consent. The dialog lists the profile, each capability (with its scope: folders, hosts, programs) and what the plugin adds. Consent binds to the content hash of every file in the plugin and to the declared capability set; any change makes it stale. Host API calls are checked against the granted capabilities and every decision is appended to `<data>/plugins/audit.log.jsonl` (owner-only, secret values never logged).

A `command` plugin runs with your user's permissions. Capabilities limit what it can ask Lumen to do, not what the program itself can do; there is no OS sandbox.

## Install, update, remove

`lumen plugin install <git URL | folder | .zip>` stages, validates and moves the plugin into `<data>/plugins/<id>`, records provenance in `plugins.lock.json`, and never grants consent. `lumen plugin update [--check]` compares with the origin; an update needs consent again.

## Authoring

`lumen plugin new <id> --profile <p>`, `lumen plugin validate`, `lumen plugin pack`. Schema: `docs/schemas/plugins/lumen-plugin.v2.schema.json`; host API table: `docs/schemas/plugins/host-api-methods.md` (host API 1.0 to 1.10).

## Limits of this build

Plugin panels and pages open in the page host (not a dedicated sidebar dock). Terminal profiles, agent entries and context-menu items are validated and listed but not yet wired to their menus. Language packs overlay only Korean and English.
