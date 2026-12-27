# Workspaces and worktrees

A workspace is the folder a session runs in. Lumen can create isolated Git worktrees next to a repository, list them in the sidebar or on the workspace board, track checkpoint metadata, clean them up, and group several repositories under a project.

## Switch workspaces

- `/workspace <path>` (alias `/cd`) switches the active session working directory.
- Jump palette (`Cmd/Ctrl+J`) switches sessions and recent workspaces.
- `/cwd <path>` changes the working directory directly.
- Open a folder by dropping it onto the window, choosing it in a worktree/workspace control, `File > Open Recent`, or `lumen <folder>` (a folder path handed to the app at launch or forwarded to the running window).

## Multiple windows

Each Lumen window is its own OS process with one workspace and one window registry entry, and all windows share the data directory.

- **New Window** — `File > New Window`, `Window > New Window`, the command palette (`Window: New window`) or `Cmd/Ctrl+Shift+N` opens a fresh window in the next free workspace (recent workspaces, the current folder's parent, then home). `lumen --new-window [<path>]` starts the same way from a terminal.
- **Workspace ownership** — a workspace belongs to one live window. Switching to a workspace owned elsewhere is blocked with a status message and focuses the owner; owned workspaces are marked in the workspace list. Launching `--new-window` at an owned workspace focuses its owner and exits.
- **Move Workspace to New Window** — `Window > Move Workspace to New Window` or the palette command hands the current workspace to a new window process, releases this window's claim and closes this window.
- **Open Windows** — `Window > Open Windows` lists the live windows (folder name and path, current window marked). Choosing another row asks that window to come forward; it raises itself on its next registry poll.
- **Restore** — the open workspace set is recorded in `windows.json`; a plain `lumen` launch with no targets reopens one window per workspace (the first in the launching process, the rest as `--new-window` processes). A plain launch with targets opens those in the primary window instead.

Sessions still merge across windows through `sessions.json` and its journal under `sessions.lock`; preferences are stored as one atomically replaced `preferences.json` (last writer wins, never torn). Each window keeps its own tabs, draft and scroll state in memory.

## New workspace dialog

Open **New workspace** from the workspace list header, the board, the command palette or `/worktree new`. The dialog picks:

1. Repository folder; multiple known repositories cycle with Left/Right.
2. **Issue or PR** (optional): enter `#42`, a forge issue or pull-request URL, or `owner/repo#42` and press Enter or **Fetch**. Lumen reads the item from the repository's GitHub or GitLab forge and prefills the worktree name, branch, base branch and prompt. A pull request uses its head branch and target branch; an issue gets `issue-<number>-<slug>`.
3. Worktree name. The folder goes where **Settings → General → Workspace directory** says; by default next to the repository as `<repo>-<name>`.
4. Under **Advanced**, the branch the worktree gets. Lumen suggests it from the name (the repository's `branchPrefix`, else the Git settings branch name pattern or prefix), and you can type another. A pull request uses its head branch.
5. Base branch, with a **Fetch** switch that fetches the branch from the remote before branching. It is on when the repository has a remote, and turning it off is remembered for that repository. When the fetch fails (offline, no access) the worktree is still created from the local base and a warning says so. With Fetch off, the dialog shows how many commits the local base is behind its remote.
6. Optional first prompt prefilled in the composer.
7. **Prompt queue**: type a prompt and press Enter to append it; queued prompts run one at a time, in order, after creation as each turn finishes.
8. **Sparse checkout**: Full checkout or one of the repository's sparse-checkout presets (`sparsePresets` in `.lumen/repo.json`), chosen with Left/Right or Space.
9. **Run setup**: copies `.worktreeinclude` entries and include globs, then runs trusted `on_worktree_created` hooks and the trusted repository setup script.

A workspace started from an issue or pull request keeps the link to it. From a Linear or Jira issue (Tasks page or the issue page) the prompt carries the issue's description and comments.

Creation runs on a worker and keeps the dialog open with its progress step and a streaming output panel. **Cancel setup** (or Escape) stops the running command; the worktree is kept. Per-command timeouts come from `timeoutSeconds` in `.lumen/hooks.json`, or `setupTimeoutSeconds` for the repository setup script. The default is 300 seconds for `on_worktree_created` commands and 3 seconds for other events.

## One task across several projects

Use this when one change needs work in more than one repository, for example a server and its client.

![Task dialog for three repositories with changed files, per-repository actions and one commit message for all](../screenshots/tasks.png)

### Create

1. Open **New workspace** and choose the first project.
2. Open **Also in other projects** and select up to seven more.
3. Enter a name and press **Create**.

Each project gets a worktree on its own branch, named as a single worktree of that project would be; a branch you type is used for all of them. Each one keeps its own default base branch, workspace folder, included files and trusted setup. A plain folder cannot join.

Lumen checks every project before it creates anything. It stops if a branch or folder already exists, if two projects would use the same folder, or if a task with that name exists.

If one repository fails later, the others stay. The grouped view opens with **Retry missing** and **Remove task**. The task is saved before the first worktree is made, so you can also retry after a restart.

### What the agent can reach

A chat in any of the task's worktrees can read and change all of them, and nothing else outside its folder. The system prompt lists each project by name, path and branch. Approval modes apply to every repository, and each keeps its own protected `.git` and `.lumen` files.

The built-in agent checks each tool call against one of these folders; one patch changes one repository. Claude Code receives `--add-dir`, Codex receives the folders as writable roots, and ACP agents receive them when they accept additional folders. An agent that does not accept them asks before using another repository. Shell commands start in the current worktree and follow the approval mode, as in any session.

Rewind works per repository: open that worktree to rewind its files.

### Review and finish

The **Tasks** section of the sidebar opens the grouped view. It shows each repository's state, changed files and commits.

- **Review diff** opens that repository in Source Control.
- **Commit**, **Push** and **Create PR** act on one repository. **Commit all** stages every change, including new files, with one message.
- **Remove task** removes the worktrees. It lists uncommitted and ignored files first and deletes them only after you confirm. A branch with commits that are not merged is kept.

### Command line

```text
lumen worktree group create --name login --repo ../server --repo ../client
lumen worktree group status --name login
lumen worktree group resume --name login
lumen worktree group remove --name login [--force]
```

`create` names the branch after the task unless a project or `--branch-prefix` sets a prefix.

Remote (SSH) folders are not supported: a task creates worktrees with `git` on this computer.

## Repository settings

`.lumen/repo.json` stores settings per repository:

```json
{
  "defaultBase": "main",
  "setupScript": "npm ci",
  "setupTimeoutSeconds": 600,
  "includeGlobs": [".env*", "config/{local,dev}.toml"],
  "sparsePresets": [{ "name": "web", "paths": ["apps/web", "packages/ui"] }],
  "env": { "STAGE": "local" },
  "runScript": "npm run dev -- --port $LUMEN_PORT",
  "archiveScript": "docker compose down"
}
```

- `defaultBase` prefills the base branch of new workspaces and the CLI when `--base` is not passed.
- `branchPrefix` starts this repository's branch in a task across projects; empty uses the Git settings prefix.
- `setupScript` runs inside each new worktree, bounded by `setupTimeoutSeconds` (1–3600, default 300). It only runs after **Settings → Repository** shows the file as trusted; editing the file withdraws trust.
- `includeGlobs` are comma-separated globs of extra files copied into new worktrees beside `.worktreeinclude` entries (symlinks, `.git`, `target` and `node_modules` skipped, existing files kept, 500-file cap).
- `sparsePresets` name path selections offered by the dialog and `--sparse <preset>` in the CLI.
- `env` sets variables for terminals, agents and scripts of the repository. The file is committed, so keep secrets out of it (see [Project variables](#project-variables-and-ports)).
- `runScript` is what **Run** on a workspace card starts.
- `archiveScript` runs inside a worktree before it is removed; a failure keeps the worktree. Trusted `on_worktree_archive` hooks run with it.

Edit these values in **Settings → Repository → Repository settings**; press Enter in a field or **Save settings**. Trust states appear as **Trust** / **Untrust** under the same pane.

## Project variables and ports

Every worktree owns a block of ten ports, so parallel worktrees do not fight over one. The block is remembered across restarts. Terminals, agent CLIs, agent commands, hooks and the setup, run and archive scripts get:

| Variable | Value |
| --- | --- |
| `LUMEN_PORT` | First port of the worktree's block (`LUMEN_PORT` to `LUMEN_PORT + 9`). |
| `LUMEN_WORKTREE` | The worktree's directory. |
| `LUMEN_ROOT` | The repository's main checkout. |
| `LUMEN_WORKSPACE_NAME` | The worktree's directory name. |

Add project variables in **Settings → Repository → Project variables** as `NAME=value`:

- **Keep on this computer** stores the value in the Lumen data folder (readable only by you). It is never written to the repository and wins over a shared value.
- **Share in repository** writes it to `env` in `.lumen/repo.json`. Shared variables apply only while the file is trusted.

Names starting with `LUMEN_` are reserved.

## Run and stop

When the trusted repository settings have a `runScript`, each workspace card has a **Run** button (also in its context menu). Run opens a terminal tab in that worktree and starts the script with the variables above; **Stop** ends the process and leaves the output in the tab.

## Parallel work

- A workspace card shows a warning mark when another worktree of the repository changes the same files (committed, uncommitted or new). The tooltip names the workspaces and files; the mark turns red when the committed work would already conflict when merged (needs Git 2.38 or newer).
- **Settings → Git → Archive finished workspaces** (off by default) moves a workspace to the Archived view when its pull request is merged or closed. Files and branch stay; the open workspace and workspaces with a running agent are left alone.

## Worktree commands

```text
/worktree new <name> [branch]      create worktree and switch to it
/worktree list                     list Git worktrees
/worktree open <path>              switch to an existing worktree
/worktree remove <path>            remove a worktree
/worktree rename <name>            rename workspace title
/worktree current                  show status and comment
/worktree board                    open the workspace board
/worktree set --comment <text> [--workspace-status <status>]
/status-note [text]                show or set the status note
```

Workspace status values are `todo`, `in-progress`, `in-review`, and `completed`. Status and comment persist per workspace and appear in the sidebar and Settings. `/status-note <text>` is shorthand for setting the comment. It saves no files. `/checkpoint` still works and says so.

## `.worktreeinclude`

List relative paths to copy into every new worktree, one per line. Blank lines and `#` comments are ignored.

```text
.env.local
config/secrets.toml
```

- Relative paths only. Parent-directory paths (`..`), absolute paths, and symlink components are skipped.
- Directories are copied recursively, except `.git`, `target`, and `node_modules`.
- Limits: 200 lines and 500 copied files per creation.

## Workspace list, cleanup, and ports

- The left column opens with the app title row (name, sidebar toggle and back/forward history), a narrow icon rail (workspaces, inbox with unread dot, tasks, automations, overflow menu with terminal/new workspace/launch agent/settings), a Search field, the Getting started row (progress ring, open and **Hide**), an Agents section with **+** to launch an agent, a divider, then **Projects** (repository groups with a monogram badge and bold name) with worktree cards: name, elapsed time or a running spinner, the agent glyph and status dot (yellow working, orange attention), a red-orange **Needs you** pill while a tool approval waits, a green pull/merge icon when a PR exists, and a moon plus muted title for idle or sleeping workspaces. The workspace list groups and filters worktrees and can sort them.
- Grouping cycles through repository, flat, workspace status and pull-request state; sorting cycles through recent, name, status and manual. Dragging a workspace card onto another reorders it, switches to manual sorting and remembers the order. Preferences persist in `workspace-nav.json`. While the first repository scan runs the section shows a **Scanning workspaces…** row; an empty view shows why it is empty and offers **Clear search** (when a query is active) or **New workspace**.
- Cards show a status lane (agent working, checkpoint status, blocked/failed, missing, locked, sleeping or archived), branch, pull-request state (open, draft, merged, closed) with a CI checks glyph (passing, failing, cancelled, pending), uncommitted count and ahead/behind counts; hover reveals the full branch, review state and CI summary. The card context menu offers Open, Rename…, Copy Path, Copy Branch, reveal in the file manager, Open in Terminal, Sleep/Wake, Archive/Restore and Remove.
- **Clean up workspaces** opens a cleanup dialog that shows evidence for each worktree: merged into base, clean working tree, ahead/behind upstream, last commit age, and locked state. Unsafe rows carry warnings; deletion requires a second confirmation.
- The ports panel scans listening TCP ports owned by processes in app workspaces every 6 seconds and summarizes them in the status bar.
- Sleeping a workspace dims it and moves it out of the Active view until opened or woken; archiving moves it to the Archived view. Scheduled automations whose workspace is sleeping or archived are skipped and record `skipped_sleeping` or `skipped_archived` instead of waking it.
- `lumen worktree set --comment <text> [--status in-review]` records what a workspace is doing; the board shows the comment beside its name. An agent working in a checkout can run it without further flags.
- CLI worktree management: `lumen worktree list|create|set|remove|sleep|archive|settings|trust` with `--repo`, `--name`, `--path`, `--branch`, `--base`, `--fetch`, `--sparse`, `--link`, repeatable `--prompt`, `--setup-script`, `--setup-timeout`, `--no-setup`, `--delete-branch`, `--force`, `--wake`, `--restore`, `--hooks`, `--untrust`, and `--json`.

## Workspace board

Open the board from the grid button in the workspace list header or `/worktree board`. It lists every workspace of every known repository with:

- workspace name, branch, repository and tags (`current`, `main`, `sleeping`, `archived`, uncommitted count, ahead/behind)
- agent state (`Idle`, `Agent working`, `N agents`)
- pull request number and state plus CI check status from the forge cache
- last commit activity
- quick actions: **Open**, **Prompt** and **Sleep** / **Wake** / **Restore**

Type a prompt in the **Prompt** field and press Enter or **Run prompt** to switch to the selected workspace, start a new session and send it. Tab switches between the prompt field and the row list; in the row list Up/Down selects, Enter opens and `s` sleeps or wakes the row. The board is read from the same background scans as the sidebar; it never blocks the window.

## Multi-repository projects

```text
/projects add <name> [root]
/projects member <project> <name> <path>
/projects open <name>
/projects status [name]
/projects none
```

A project groups several member repositories and reports each member's Git status. The active project is stored in `projects.json`.

## Related pages

- [Settings](settings.md)
- [Git and source control](git-source-control.md)
- [CLI reference](../reference/cli.md)
- [File formats and data layout](../reference/file-formats.md)
- [Slash commands reference](../reference/slash-commands.md)
