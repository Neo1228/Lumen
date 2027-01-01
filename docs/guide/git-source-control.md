# Git and source control

The Source Control panel and diff viewer cover staging, commits, branch work, review notes, and merge conflicts without leaving Lumen. Commands run bounded `git` subprocesses in the workspace.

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

## Views: Changes, History, Stashes, Branches

A switcher under the branch row picks the view of the tab.

- **Changes** is the file list and commit box described above.
- **History** shows the recent commits (120 per page, **Load more** for the next) with a lane graph: vertical runs for branches, elbows where a branch forks or merges, a ring for a merge commit and a ringed node for `HEAD`. Ref chips mark `HEAD`, branches, remote branches and tags. The scope pill switches between all branches (every branch, remote and tag) and the current branch. Click a commit to open its page: author, date, full message, the changed files with line counts, and a copy-hash button. A file opens its diff against the first parent (a merge commit is shown against its first parent; a root commit against nothing).
- **Stashes** lists saved stashes with branch and age. The field above the list names a new stash; **Stash** saves tracked and untracked changes. **Apply** keeps the stash, **Pop** applies and removes it, **Drop** asks first.
- **Branches** lists local and remote branches (current first, ahead/behind counts). Click a row or its arrow to switch (a remote branch gets a tracking local branch), use the pencil to rename, the bin to delete. **New** opens the name field; names git would reject are refused before anything runs. Deleting asks first; a branch with unmerged commits asks a second time before it is force-deleted.

## Selecting several files

Hovering a changed file shows a checkbox where its icon is. Click it, or Cmd/Ctrl-click a row, to add the file to the selection; Shift-click selects the range from the last click. While files are selected a bar above the list shows the count with **Stage**, **Unstage**, **Discard** and **Clear**. Discarding the selection asks first and removes only the selected files. Files that leave the list (committed, reverted outside Lumen) drop out of the selection.

## Undo, rebase and unfinished operations

The commit menu adds **Stash changes**, **Undo last commit**, **Rebase onto base** and **Create pull request…**. Undo asks first, then soft-resets: the commit's changes stay staged and its message returns to the commit box. Rebase replays the branch onto the comparison base; if it stops, a banner names the operation (merge, rebase, cherry-pick or revert) with **Continue** (blocked while conflicts remain), **Skip** and **Abort**. A bisect has only **Abort**, which ends it.

An operation that Lumen did not start shows as **found, not started here**, with the steps and options it holds. An agent's command can leave such files behind, so the buttons appear only after you press **I started this**. If you did not, delete its files in `.git`: `rebase-merge`, `rebase-apply`, `sequencer`, `MERGE_HEAD`, `CHERRY_PICK_HEAD`, `REVERT_HEAD` or `BISECT_LOG` and `BISECT_START`. An operation that could make git start a program (`exec` lines, a merge strategy that is not git's own, a file git does not write there) is refused in any case: the message names what it found and the commands for a terminal. **Abort** works also with `exec` lines, because it runs none of them.

## Files with a filter

When only the repository's own configuration defines the filter of a file (git-crypt, nbstripout), Lumen does not run it to show changes, since a program would start with every look. Where the [command sandbox](agent-chat.md#command-sandbox) is available, the filter runs in there to see whether the file is changed at all, and a file that is not is left out of the list. The row of another one says **filter not applied**, and its diff shows also what the filter would remove.

Git has no copy of what a filter removes, such as the outputs of a notebook or a local password:

- **Stage** and **Commit** of the whole file run the filter. Single hunks are not offered, because they would bring what the filter removes into the commit.
- **Discarding** the file loses that content for good. The question says so and offers **Open file**.
- Discarding a section, a folder or a selection, and **Stash changes**, leave these files alone.

## Nested repositories

Before it stages, commits or switches, Lumen looks at every repository nested in yours (submodules included), because git would run programs their settings name. It remembers the answer until one changes. With more than 300 of them, or when the looks take longer than 20 seconds together, the action is refused; run git in a terminal then.

## Failed push or pull

A failed push, pull, sync or fetch keeps the git output in the notice and adds a recovery card that names the cause and offers the fix: **Pull** or **Force push (with lease)** after a rejected push, **Publish branch** when there is no upstream, **Open conflicts** after a conflicted pull, **Stash changes** when local changes block a pull, **Try again** for credentials and network failures. **Fix with AI** sends the failure, the branch and its upstream to the active agent. Nothing runs without a click.

## Pull request dialog

**Create pull request…** opens a dialog with title, description, reviewers and **Open as draft**. The title and description are generated from the branch's commits and changed files against the base (**Regenerate** rebuilds them). **Draft with AI** asks the agent to write them from the branch's diff. **Create** pushes the branch first when it is not published, then runs `gh pr create` (or `glab mr create` for GitLab remotes) with the reviewers, draft flag and base; the link appears in the dialog with **Copy link**. `Cmd/Ctrl+Enter` creates, `Esc` closes.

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

## Secrets

Commit, push and pull request (title and description) are scanned first, from the panel, the slash commands and a task's buttons. Commit looks at the staged lines and the message; push at every commit the push remote does not have yet, with their messages, up to 16 MB. Files git treats as binary are read unless they hold a NUL byte.

- A provider key, a private key or a webhook address stops the action and shows file, line and rule, never the value. **Cancel**, or go on with **Commit anyway** / **Push anyway**. A commit you let through is asked about again at push.
- A `name = value` guess only warns.
- Placeholders pass, and so does a line with a `gitleaks:allow` comment.
- An agent's `git commit` or `git push` with a finding is asked about in every mode that asks, with the finding on the card.

A commit from a remote client is refused with the finding; commit it from the desktop app or a terminal. Commits made in a terminal are not scanned.

## Diff viewer

Open a diff from the panel or `/diff [staged] [path]`.

- Syntax-colored unified diff in the right pane, up to 3,000 lines or 300 KB; larger diffs are truncated with a notice.
- Split and inline layouts, wrap toggle, and fold expansion. Long lines scroll sideways and changed words are marked.
- **Ignore whitespace changes** hides whitespace-only edits, and **Show all changed files** reviews every changed file in one diff.
- Hunk actions stage, unstage, or discard individual hunks where allowed.
- Line selection supports review notes. Shift-click the `+` of a second line (or Shift-click after clicking a line) to make one note cover a range: the lines get a rule in the gutter and the card quotes up to four lines of the code. Notes sent to the agent carry `Lines: a-b` and a `Quote:` block.
- **Send notes** hands the unsent notes to the workspace's agent: the agent CLI running in a terminal tab when it is newer than the chat conversation, otherwise the chat. While a chat turn runs, the notes are queued and sent after it.
- `/note <text>` sends the selected viewer line to the chat as a review note.
- A note card has **Edit note** and **Delete note**. Editing turns the card into the draft with its text filled in; saving replaces the text and marks the note unsent again.
- Review notes are stored per repository under `review-notes/<hash>.json` in the data directory.

## Who wrote each line

Changed lines in the diff viewer can say whether the agent or you wrote them. Each marker has its own shape, so colour is not needed to tell them apart, and hovering it names the author:

- A robot: written by the agent.
- A person: changed by you.
- A question mark: unknown.

When a diff has at least one known line, the header adds an **All / Agent / Mine** filter and a count per author. Filtering hides the hunks without a matching line and fades the other changed lines in the hunks that remain.

![Diff view with the All, Agent and Mine filter, a count per author and a marker on each changed line](../screenshots/diff-authors.png)

Lumen records authorship at the moment of a write and never guesses afterwards:

| Write | Marked as |
|---|---|
| A file tool of the built-in agent, a subagent, or a CLI agent running a chat | Agent |
| Claude Code in a terminal tab, with [agent status hooks](agent-clis.md) turned on (`Write`, `Edit` and `MultiEdit`) | Agent |
| Saving in the editor, and workspace search and replace | Mine |
| What a formatter rewrites during format on save | Unknown |
| Shell commands, other editors, git commands, and anything written before tracking began | Unknown |

Authors follow the content. Staging, committing and moving a file keep them. Undo, discard, checkpoint restore and switching branches bring back the authors that the content had before. Removed lines are marked in working tree, staged and last-turn diffs only. In commit, branch and range diffs a file is marked only if Lumen saw exactly that content.

Turn it off with **Settings → Line authorship in diffs**. What is stored is described in [File formats](../reference/file-formats.md).

## Merge conflicts

Conflict files open in the conflict view with each block labeled by branch side and optional base. Each block offers **Accept Ours**, **Accept Theirs**, and **Accept Both** in place. Resolving the last block stages the file and clears the **Conflicts** section. You can also edit the file manually in the editor and stage it. **Resolve with agent** hands the conflicted files to the workspace's agent.

## Related pages

- [Workspaces and worktrees](workspaces-worktrees.md)
- [Forge integrations](forge.md)
- [Files and viewer](files.md)
- [Slash commands reference](../reference/slash-commands.md)
