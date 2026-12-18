# Agent chat

The chat tab combines provider requests, tool timelines, approvals, and subagent status in one view. Use the status bar and composer to switch sessions, models, modes, and approval policy.

## Basic flow

1. Type a request in the composer and send it with `Enter` or `Cmd/Ctrl+Enter`.
2. The reply streams in with a `Thought for Ns` and `Used N tools` timeline.
3. When a tool call hits the approval policy, choose **Approve** or **Deny** in the approval card.
4. Stop the main turn and active subagents with `Esc`, `/stop`, or `Cmd/Ctrl+.`.
5. Scroll more than 48 px above the bottom to reveal the **jump to latest** button.

`Shift+Enter` inserts a newline. `↑` in an empty draft recalls the last sent prompt. Selection, clipboard, undo, and IME composition work in the composer.

## Modes and approvals

| Mode | Tool scope |
| --- | --- |
| Plan | Read and search tools only |
| Build | Workspace tools; mutating tools follow the approval policy |
| Full | Unrestricted tool scope |

| Policy | Behavior |
| --- | --- |
| `ask` | Show an approval card for every mutating tool call |
| `auto` | Approve mutating tool calls automatically |
| `deny` | Refuse mutating tool calls |

Switch with `/mode <plan|build|full>` and `/approvals <auto|ask|deny>`. A pending approval request is denied after 300 seconds. **Stop** denies all waiting requests.

## Providers and models

```text
/models                   open the model picker
/model <query>            select a model by partial name or ID
/provider <id>            select a model from an available provider
/effort <level>           set reasoning effort
/status                   provider, model, and session summary
/usage                    token and cost summary
```

- Providers: `opengateway`, `lumen-native`, `codex-cli`, `claude-cli`, `ollama`.
- Effort levels: `minimal`, `low`, `medium`, `high`, `xhigh`, `ultra`, `persistent`, `max`. Each provider exposes a subset.
- OpenGateway retries transient failures with bounded exponential backoff, rotates API keys and base URLs, and falls back to the next model when a request fails before producing output.
- Lumen Native tools: `list_dir`, `read_file`, `write_file`, `file_hash`, `replace_in_file`, `search_files`, `run_command`. Write tools accept `expected_hash` for optimistic concurrency.

For credential precedence and variables, see [Environment variables](../reference/environment.md) and [File formats](../reference/file-formats.md).

## Subagents

```text
/spawn <scout|reviewer|worker|tester> <prompt>
/agents
/agents show <id>
/agents stop <id>
/agents clear
```

| Role | Behavior |
| --- | --- |
| `scout` | Read-only investigation; always runs with Plan scope |
| `reviewer` | Read-only review; always runs with Plan scope |
| `worker` | Implementation work |
| `tester` | Verification and test work |

The sidebar and transcript roster show live status, elapsed time, tokens, and a stop control. Select an agent to open the bottom sheet with its output and state.

## Timeline and rendering

- User bubbles, thought and tool timeline, Markdown headings, lists, quotes, tables, inline code, syntax-highlighted fenced code, and copy buttons
- Grouped tool cards and error states
- Approval cards with Deny and Approve controls
- `Cmd/Ctrl+K` command palette for models, effort, mode, stopping, and export
- `Cmd/Ctrl+F` to search inside chat

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Provider not ready | `OPENGATEWAY_API_KEY` or `LUMEN_PROVIDER_CONFIG`; Settings General and Agent panes |
| Tool call waiting | Pending approval card and status-bar approval policy; return with `/approvals ask` |
| Reply stops at the tool budget | Send "continue" or raise `LUMEN_NATIVE_MAX_TURNS` (1–200) |
| Quota error | The provider error appears in the thread. Check key and billing state |

## Related pages

- [Sessions and history](sessions.md)
- [Configuration and data directories](../getting-started/configuration.md)
- [Slash commands reference](../reference/slash-commands.md)
- [Security model](../architecture/security.md)
