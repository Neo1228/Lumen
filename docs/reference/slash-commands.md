# Slash command reference

Every routed slash command in `crates/lumen-state/src/slash/table.rs`. Primary names come first; aliases follow on the same row. `/help` prints the same usage strings at runtime. Prefix suggestions appear after three characters when the prefix matches exactly one name across the table. There are 90 entries and 109 routed names (plus dynamic MCP prompt commands).

| Command | Usage | What it does |
| --- | --- | --- |
| `/new` | /new [title] | Start a new session |
| `/stop` | /stop | Stop the running turn |
| `/retry` | /retry | Run the last turn again |
| `/clear` | /clear | Clear the transcript; `/rewind restore` brings it back |
| `/undo` | /undo | Same as `/rewind 1` |
| `/rewind` | /rewind [n\|restore\|files [n]\|confirm\|cancel] | Remove recent turns, restore them, or restore changed files |
| `/delete` | /delete | Delete the session |
| `/copy` | /copy | Copy the last answer |
| `/rename` | /rename <title> | Rename the session |
| `/search` | /search <query> | Search saved sessions |
| `/sessions` | /sessions [n\|title] | List or switch sessions |
| `/fork` | /fork [title] | Copy the session into a new one |
| `/side, /btw` | /side <question> | Ask a question in a forked session |
| `/compact` | /compact [focus] | Summarise older turns |
| `/goal` | /goal [objective\|clear] [--check <command>] | Set or clear the session goal; with `--check`, a command decides when it is met |
| `/review` | /review [focus] | One reviewer reads the uncommitted changes and leaves review notes |
| `/plan` | /plan [off] | Turn plan mode on or off |
| `/tree` | /tree | Show which sessions were forked from which |
| `/export` | /export [--raw] [path] | Save the transcript as Markdown |
| `/newfile` | /newfile <path> | Create a file |
| `/newdir` | /newdir <path> | Create a folder |
| `/mv` | /mv <from> <to> | Move or rename a path |
| `/undelete` | /undelete | Put back the last path moved to the Trash |
| `/cancel` | /cancel | Cancel a running file operation |
| `/rm` | /rm [-r] <path> | Move a path to the Trash |
| `/workspace, /cd` | /workspace [path] | Show or change the workspace |
| `/files` | /files | Show the file tree |
| `/open` | /open <path> | Open a file |
| `/close` | /close | Close the viewer |
| `/find` | /find <query> | Find text in the open file |
| `/grep` | /grep [-F] <pattern> | Search the workspace |
| `/preview` | /preview | Toggle the file preview |
| `/edit` | /edit | Edit the open file |
| `/save, /save!` | /save[!] | Save the editor (`!` overwrites a changed file) |
| `/reload, /discard` | /reload | Discard editor changes and read the file again |
| `/format` | /format | Format the open file |
| `/format-on-save` | /format-on-save [on\|off] | Turn formatting on save on or off |
| `/vim` | /vim [on\|off] | Turn Vim bindings on or off |
| `/lsp` | /lsp <server command>\|status\|servers\|restart\|stop\|diagnostics\|format\|refs\|impl\|type\|outline\|symbols <query>\|actions\|signature\|rename <name> | Start and use a language server |
| `/diagnostics, /diag` | /diagnostics [path] | Show problems for a file |
| `/approvals, /approval` | /approvals [auto\|ask\|deny] | Replaced by `/permission`. `rules` and `forget N` manage the always-allowed commands |
| `/keepawake, /awake` | /keepawake [off\|busy\|always] | Keep the computer awake |
| `/notify` | /notify [on\|off\|mute\|unmute] | Control desktop notifications |
| `/terminal, /term` | /terminal [restart\|close\|clear\|reset\|rename <title>\|cwd\|new\|next\|prev\|tab close] | Control the terminal |
| `/chat` | /chat | Show the chat |
| `/settings` | /settings [close] | Open or close Settings |
| `/inbox` | /inbox [read\|unread <n>\|clear] | Read or clear notifications |
| `/status-note, /checkpoint` | /status-note [--comment <text>] | Set the workspace status note; saves no files |
| `/mcp` | /mcp [status\|trust\|untrust] | Show or trust MCP servers |
| `/debug, /dbg` | /debug [adapter program args\|continue\|next\|step\|out\|pause\|eval\|panel\|stop] | Run the debugger |
| `/dap` | /dap | Removed: points to `/debug`, and goes away in the next release |
| `/worktree, /wt` | /worktree new\|list\|remove\|open\|board | Manage worktrees |
| `/diff` | /diff [staged] [path] | Show Git changes |
| `/git` | /git status\|stage\|commit\|push\|pr | Run Git actions |
| `/quick` | /quick <query> | Open a file by name |
| `/jump` | /jump | Jump to a session or workspace |
| `/note` | /note <text> | Add a review note |
| `/browser, /url` | /browser panel\|open <url>\|state\|tabs\|back\|forward\|reload\|stop\|find\|console\|network\|emulate\|clear\|shot\|history\|design\|annotations | Drive the browser panel |
| `/design` | /design <selector> [-- note] | Annotate a page element |
| `/spawn, /agent` | /spawn <scout\|reviewer\|worker\|tester> <prompt> | Start a subagent |
| `/agents` | /agents [show <id>\|stop <id>\|clear] | List, show or stop subagents |
| `/models` | /models | List models |
| `/model` | /model <query> | Choose a model |
| `/provider` | /provider <id> | Choose a provider |
| `/effort` | /effort <level> | Set reasoning effort |
| `/permission, /permissions` | /permission <plan\|ask\|edit\|auto\|full> | Set what agents may do without asking |
| `/mode` | /mode <plan\|build\|full> | Replaced by `/permission` |
| `/run` | /run <shell command> | Run a shell command |
| `/cwd` | /cwd <path> | Change the working folder |
| `/status` | /status | Show session status |
| `/usage` | /usage | Show usage |
| `/context` | /context | Show what fills the model context |
| `/stats` | /stats [csv] | Show token statistics |
| `/evidence` | /evidence [export] | Show what this chat's turns ran, changed and spent, or export it |
| `/history` | /history [query] | Show session history |
| `/artifacts` | /artifacts | Open Artifacts |
| `/skills` | /skills [new\|command] | Open Skills, or create one |
| `/save-skill` | /save-skill [name] | Draft a skill from this finished chat, to edit and save |
| `/account, /accounts, /profile` | /account [name] | Show or switch accounts |
| `/theme` | /theme [dark\|light] | Choose dark or light |
| `/split` | /split [on\|off\|vertical\|horizontal\|axis] | Split the centre pane |
| `/layout` | /layout reset | Reset the panel layout |
| `/hooks` | /hooks [status\|trust\|untrust] | Show or trust hooks |
| `/plugins, /plugin` | /plugins list\|trust\|untrust\|enable\|disable\|reload | Manage plugins |
| `/automate, /automation, /automations` | /automate add\|list\|enable\|disable\|remove\|run\|history | Manage automations |
| `/projects, /project` | /projects add\|member\|open\|none\|status | Manage multi-repository projects |
| `/forge, /gh` | /forge status\|prs\|pr-view\|checks\|issues\|create-pr\|comment\|merge | Work with pull requests and issues |
| `/tasks` | /tasks [refresh] | Open tasks |
| `/linear` | /linear status\|search\|create | Work with Linear |
| `/jira` | /jira status\|search\|create | Work with Jira |
| `/keys` | /keys | Show keyboard shortcuts |
| `/help` | /help | List commands |

Dynamic MCP prompt commands (`/mcp-prompts`, `/mcp-resources`, `/mcp-read`, `/mcp:<server>:<prompt>`) are added by connected MCP servers and are not static table rows.

## Notes

- The router matches the first word exactly. An unrecognized `/word` is not sent: Lumen says so and keeps your text in the message box. A CLI agent gets unknown commands as typed. A first word with a second `/`, such as `/usr/bin/env`, is ordinary text.
- `/checkpoint` is the old name of `/status-note`. It saves no files; file restore points are made while the agent edits.
- Commands that change persistent settings save immediately: `/permission`, `/approvals`, `/keepawake`, `/notify`, `/theme`, `/vim`, `/format-on-save`, `/workspace`, `/cwd`, `/mode`, `/model`, `/provider`, `/effort`.
- `!command` in the composer runs a local shell command; slash commands do not.
- Plugin aliases resolve before the built-in table for active trusted plugins.
- The `lumen remote` REPL routes `/new`, `/sessions`, `/open`, `/diff`, `/git`, `/spawn`, `/agents`, `/permission`, `/approvals`, and `/keepawake`, and handles `/help`, `/approve`, `/deny`, `/stop`, and `/quit` directly. It refuses `/approvals auto` and every permission looser than the one stored on the machine, any other slash command, and any `!cmd`.
- Subcommand argument details live in the guide pages linked from the [documentation index](../README.md).

`/skill:<name> [request]` expands an enabled skill from the Skills page into a prompt; `/skill:` appears in the slash suggestion popover with the skill description. The popover also lists workspace custom commands, MCP prompts (`/mcp:<server>:<name>`) and all built-in commands filtered by the typed `/` prefix.
