# Workspaces and worktrees

A workspace is the folder a session runs in. Lumen can create isolated Git worktrees next to a repository, list them in the sidebar, track checkpoint metadata, clean them up, and group several repositories under a project.

![Workspace list](../screenshots/lumen-workspaces.png)

## Switch workspaces

- `/workspace <path>` (alias `/cd`) switches the active session working directory.
- Jump palette (`Cmd/Ctrl+J`) switches sessions and recent workspaces.
- `/cwd <path>` changes the working directory directly.
- Open a folder by dropping it onto the window or choosing it in a worktree/workspace control.

## New workspace dialog

Open **New workspace** from the command palette or workspace list. The dialog picks:

1. Repository folder and base branch
2. Worktree name; the new directory is created next to the repository as `<repo>-<name>`
3. Optional first prompt
4. Setup hooks from the repository's trusted `.lumen/hooks.json`

Creation runs on a worker with step reporting. After checkout, Lumen copies entries listed in `.worktreeinclude` and runs trusted `on_worktree_created` hook commands.

## Worktree commands

```text
/worktree new <name> [branch]      create worktree and switch to it
/worktree list                     list Git worktrees
/worktree open <path>              switch to an existing worktree
/worktree remove <path>            remove a worktree
/worktree rename <name>            rename workspace title
/worktree current                  show status and comment
/worktree set --comment <text> [--workspace-status <status>]
/checkpoint [text]                 show or set checkpoint
```

Workspace status values are `todo`, `in-progress`, `in-review`, and `completed`. Status and comment persist per workspace and appear in the sidebar and Settings. `/checkpoint <text>` is shorthand for setting the comment.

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

- The workspace list groups and filters worktrees and can sort them. Preferences persist in `workspace-nav.json`.
- **Clean up workspaces** opens a cleanup dialog that shows evidence for each worktree: merged into base, clean working tree, ahead/behind upstream, last commit age, and locked state. Unsafe rows carry warnings; deletion requires a second confirmation.
- The ports panel scans listening TCP ports owned by processes in app workspaces every 6 seconds and summarizes them in the status bar.
- CLI worktree management: `lumen worktree list|create|remove` with `--repo`, `--name`, `--branch`, `--base`, `--delete-branch`, and `--force`.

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

- [Git and source control](git-source-control.md)
- [CLI reference](../reference/cli.md)
- [File formats and data layout](../reference/file-formats.md)
- [Slash commands reference](../reference/slash-commands.md)
