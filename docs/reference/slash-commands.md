# Slash command reference

Every routed slash command in `crates/lumen-state/src/slash/table.rs`. Primary names come first; aliases follow on the same row. `/help` prints the same usage strings at runtime. Prefix suggestions appear after three characters when the prefix matches exactly one name across the table. There are 88 entries and 107 routed names (plus dynamic MCP prompt commands).

| Command | Usage |
| --- | --- |
| `/new` | /new [title] |
| `/stop` | /stop |
| `/retry` | /retry |
| `/clear` | /clear |
| `/undo` | /undo |
| `/rewind` | /rewind [n\|restore\|files [n]\|confirm\|cancel] |
| `/delete` | /delete |
| `/copy` | /copy |
| `/rename` | /rename <title> |
| `/search` | /search <query> |
| `/sessions` | /sessions [n\|title] |
| `/fork` | /fork [title] |
| `/side, /btw` | /side <question> |
| `/compact` | /compact [focus] |
| `/goal` | /goal [objective\|clear] |
| `/plan` | /plan [off] |
| `/tree` | /tree |
| `/export` | /export [path] |
| `/newfile` | /newfile <path> |
| `/newdir` | /newdir <path> |
| `/mv` | /mv <from> <to> |
| `/undelete` | /undelete |
| `/cancel` | /cancel |
| `/rm` | /rm [-r] <path> |
| `/workspace, /cd` | /workspace [path] |
| `/files` | /files |
| `/open` | /open <path> |
| `/close` | /close |
| `/find` | /find <query> |
| `/grep` | /grep <query> |
| `/preview` | /preview |
| `/edit` | /edit |
| `/save, /save!` | /save[!] |
| `/reload, /discard` | /reload |
| `/format` | /format |
| `/format-on-save` | /format-on-save [on\|off] |
| `/vim` | /vim [on\|off] |
| `/lsp` | /lsp <server command>\|status\|servers\|restart\|stop\|diagnostics\|format\|refs\|impl\|type\|outline\|symbols <query>\|actions\|signature\|rename <name> |
| `/diagnostics, /diag` | /diagnostics [path] |
| `/approvals, /approval` | /approvals [auto\|ask\|deny] |
| `/keepawake, /awake` | /keepawake [off\|busy\|always] |
| `/notify` | /notify [on\|off\|mute\|unmute] |
| `/terminal, /term` | /terminal [restart\|close\|clear\|reset\|rename <title>\|cwd\|new\|next\|prev\|tab close] |
| `/chat` | /chat |
| `/settings` | /settings [close] |
| `/inbox` | /inbox [read\|unread <n>\|clear] |
| `/checkpoint` | /checkpoint [--comment <text>] |
| `/mcp` | /mcp [status\|trust\|untrust] |
| `/debug, /dbg` | /debug [adapter program args\|continue\|next\|step\|out\|pause\|eval\|panel\|stop] |
| `/dap` | /dap [adapter program args\|stop] |
| `/worktree, /wt` | /worktree new\|list\|remove\|open\|board |
| `/diff` | /diff [staged] [path] |
| `/git` | /git status\|stage\|commit\|push\|pr |
| `/quick` | /quick <query> |
| `/jump` | /jump |
| `/note` | /note <text> |
| `/browser, /url` | /browser panel\|open <url>\|state\|tabs\|back\|forward\|reload\|stop\|find\|console\|network\|emulate\|clear\|shot\|history\|design\|annotations |
| `/design` | /design <selector> [-- note] |
| `/spawn, /agent` | /spawn <scout\|reviewer\|worker\|tester> <prompt> |
| `/agents` | /agents [show <id>\|stop <id>\|clear] |
| `/models` | /models |
| `/model` | /model <query> |
| `/provider` | /provider <id> |
| `/effort` | /effort <level> |
| `/mode` | /mode <plan\|build\|full> |
| `/run` | /run <shell command> |
| `/cwd` | /cwd <path> |
| `/status` | /status |
| `/usage` | /usage |
| `/context` | /context |
| `/stats` | /stats [csv] |
| `/history` | /history [query] |
| `/artifacts` | /artifacts |
| `/skills` | /skills [new\|command] |
| `/account, /accounts, /profile` | /account [name] |
| `/theme` | /theme [dark\|light] |
| `/split` | /split [on\|off\|vertical\|horizontal\|axis] |
| `/layout` | /layout reset |
| `/hooks` | /hooks [status\|trust\|untrust] |
| `/plugins, /plugin` | /plugins list\|trust\|untrust\|enable\|disable\|reload |
| `/automate, /automation, /automations` | /automate add\|list\|enable\|disable\|remove\|run\|history |
| `/projects, /project` | /projects add\|member\|open\|none\|status |
| `/forge, /gh` | /forge status\|prs\|pr-view\|checks\|issues\|create-pr\|comment\|merge |
| `/tasks` | /tasks [refresh] |
| `/linear` | /linear status\|search\|create |
| `/jira` | /jira status\|search\|create |
| `/keys` | /keys |
| `/help` | /help |

Dynamic MCP prompt commands (`/mcp-prompts`, `/mcp-resources`, `/mcp-read`, `/mcp:<server>:<prompt>`) are added by connected MCP servers and are not static table rows.

## Notes

- The router matches the first word exactly; an unrecognized `/word` is treated as text. Use `/help` to confirm usage.
- Commands that change persistent settings save immediately: `/approvals`, `/keepawake`, `/notify`, `/theme`, `/vim`, `/format-on-save`, `/workspace`, `/cwd`, `/mode`, `/model`, `/provider`, `/effort`.
- `!command` in the composer runs a local shell command; slash commands do not.
- Plugin aliases resolve before the built-in table for active trusted plugins.
- The `lumen remote` REPL routes `/new`, `/sessions`, `/open`, `/diff`, `/git`, `/spawn`, `/agents`, `/approvals`, and `/keepawake`, and handles `/help`, `/approve`, `/deny`, `/stop`, and `/quit` directly. It refuses `/approvals auto`, any other slash command, and any `!cmd`.
- Subcommand argument details live in the guide pages linked from the [documentation index](../README.md).

`/skill:<name> [request]` expands an enabled skill from the Skills page into a prompt; `/skill:` appears in the slash suggestion popover with the skill description. The popover also lists workspace custom commands, MCP prompts (`/mcp:<server>:<name>`) and all built-in commands filtered by the typed `/` prefix.
