# Automations

Automations run a prompt in a workspace on a schedule. Definitions live in `automations.json`, and each run appends to `automations.runs.jsonl` in the data directory.

## Manage automations

```text
/automate add <name> --schedule <expr> --workspace <dir> --prompt <text> [--precheck <cmd>] [--fresh-worktree]
/automate list
/automate enable <id>
/automate disable <id>
/automate remove <id>
/automate run <id>
/automate history
```

Aliases: `/automation`, `/automations`. New automations start disabled. Enable one after checking its schedule and prompt.

The **Settings → Agents** pane (Automations section) lists definitions with enable, run now, and remove controls.

The editor offers a preset only when it can write the schedule back unchanged; anything else opens as **Custom cron**. **Hourly** edits the minute alone. Removing an automation also removes its run history. **Settings → General → Confirm deleting an automation** turns the confirmation off.

## Schedule syntax

```text
[TZ=<zone>] [CATCHUP=skip|once|all] <preset | min hour dom mon dow>
```

- A schedule without `TZ=` runs in UTC. The Automations editor starts a new schedule in this computer's time zone. `TZ=` accepts a fixed offset (`+09:00`, `±HHMM`, `±HH`, `UTC`, `Z`, `-12:00` to `+14:00`) or an IANA region such as `America/New_York` read from the system tz database (Windows has none, so Lumen carries its own copy).
- Presets: `@hourly`, `@daily`, `@weekdays`, `@weekends`, `daily@HH:MM`, `weekdays@HH:MM`, `weekends@HH:MM`, `hourly@MM`.
- Cron fields: `min hour dom mon dow` with `*`, `*/n`, `a-b`, `a-b/n`, comma lists, and single values.
- `CATCHUP=skip` (default) runs a missed slot only while it is at most 5 minutes late.
- `CATCHUP=once` runs one catch-up for slots missed in the last 7 days.
- `CATCHUP=all` runs every missed slot in that window, oldest first, up to 24 runs.

## Precheck and run

An automation may define `--precheck <shell command>`. Before launching the prompt, Lumen runs the precheck on a worker thread with bounded time and output.

| Outcome | Recorded status |
| --- | --- |
| Precheck passed | `ready`; prompt starts in the automation workspace |
| Precheck failed | `skipped_precheck` with the detail text |
| Workspace sleeping | `skipped_sleeping`; the workspace stays asleep until opened or woken |
| Workspace archived | `skipped_archived`; the workspace stays archived until restored |
| Fresh worktree failed | `failed` with the git reason in the detail |

With `--fresh-worktree` (the Automations editor's **New run** workspace mode), each ready run creates a new sibling git worktree on its own `automation/<name>` branch and launches the prompt there; the original workspace is left untouched. If the worktree cannot be created the run records `failed`.

Only one precheck job runs at a time. Dispatch cursors and per-automation leases live in `automations.cursor.json` and `automations.leases/` so multiple Lumen processes on one data directory do not double-run a slot.

## Runtime behavior

- Scheduled polling runs in the desktop app and in `lumen serve`. One-shot `lumen ask` and other headless CLI commands disable external polling.
- A due automation starts a new session (or agent terminal) in its workspace without switching the window to it, and records the run. A run that cannot start records the reason. Sleeping or archived workspaces are skipped without being woken; wake them from the workspace list, board or `lumen worktree sleep --wake` to let their automations run again.
- `/automate history` prints the latest 20 runs with id, status, and detail.

## Related pages

- [Plugins, hooks, and MCP](extensions.md)
- [Remote, serve, and companion](remote-companion.md)
- [File formats and data layout](../reference/file-formats.md)
- [Slash commands reference](../reference/slash-commands.md)
