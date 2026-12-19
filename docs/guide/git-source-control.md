# Git and source control

The Source Control panel and diff viewer cover staging, commits, branch work, review notes, and merge conflicts without leaving Lumen. Commands run bounded `git` subprocesses in the workspace.

![Source Control panel](../screenshots/lumen-source-control.png)

## Open Source Control

- Toggle the panel with `Cmd/Ctrl+Shift+G`, `/git panel` (alias `/git scm`), or the command palette **Show Source Control**.
- The panel appears in the right inspector with sections in this order:

| Section | Contents |
| --- | --- |
| Conflicts | Unmerged paths |
| Staged | Index changes |
| Changes | Working tree changes |
| Untracked | New untracked files |
| Committed on Branch | Commits on this branch since the comparison base |

Stage, unstage, and discard paths or sections from row controls. Discarding asks for confirmation first. In the tree view, hovering a folder row shows **Stage folder**, **Unstage folder** and **Discard folder** (the discard asks first). Right-click a file row for **View Changes**, **Open File**, **Stage** or **Unstage**, **Discard Changes**, **Copy Path**, **Copy Relative Path** and the file-manager reveal; a folder row offers the path actions. Row names are cut in the middle so the extension stays visible, and hovering a row shows the full path. Choose the comparison base branch from the base picker to change the **Committed on Branch** range.

## Commit and remote actions

The commit box supports **Generate commit message with agent**, which sends the staged diff (up to 60 KB) to the active agent and fills the commit box with the reply when the turn ends.

The commit menu exposes:

- Commit, commit and push, commit and sync
- Amend
- Pull, fetch, push, sync, force push

Each action is checked against the current branch state and reports failure text in the panel notice.

## Slash commands

```text
/git status                    short branch and working tree status
/git panel                     show Source Control
/git diff [staged] [path]      open diff in the viewer (alias /diff)
/git log                       last 8 commits on one line
/git stage [path]              stage a path, or all changes without a path
/git unstage [path]            unstage a path, or all staged changes
/git commit <message>          commit staged changes
/git amend [message]           amend the last commit
/git push | force-push         push, or push with force-with-lease
/git pull | fetch | sync       remote operations
/git pr <title>                create a pull request with gh
```

Commit, stage, and diff tasks run off the UI thread. A diff that finishes after the workspace changed is discarded with a notice.

## Diff viewer

Open a diff from the panel or `/diff [staged] [path]`.

- Syntax-colored unified diff in the right pane, up to 3,000 lines or 300 KB; larger diffs are truncated with a notice.
- Split and inline layouts, wrap toggle, and fold expansion.
- Hunk actions stage, unstage, or discard individual hunks where allowed.
- Line selection supports review notes. `/note <text>` sends the selected viewer line to the chat as a review note.
- A note card has **Edit note** and **Delete note**. Editing turns the card into the draft with its text filled in; saving replaces the text and marks the note unsent again.
- Review notes are stored per repository under `review-notes/<hash>.json` in the data directory.

## Merge conflicts

Conflict files open in the conflict view with each block labeled by branch side and optional base. Each block offers **Accept Ours**, **Accept Theirs**, and **Accept Both** in place. Resolving the last block stages the file and clears the **Conflicts** section. You can also edit the file manually in the editor and stage it.

## Related pages

- [Workspaces and worktrees](workspaces-worktrees.md)
- [Forge integrations](forge.md)
- [Files and viewer](files.md)
- [Slash commands reference](../reference/slash-commands.md)
