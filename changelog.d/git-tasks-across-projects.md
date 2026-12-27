section: Added

- One task can span several projects. In **New workspace**, choose other projects to create the same branch in each, with each project's branch prefix, worktree location and setup. The agent can read and change exactly those worktrees. A grouped view shows each repository's changes and commits, pushes, opens pull requests and removes them together. A partly created task can be retried or removed, and uncommitted or ignored work is never deleted without asking.
- `lumen worktree group create|list|status|resume|remove` does the same from the command line.
- `.lumen/repo.json` accepts `branchPrefix`, also editable in **Settings → Repository** and with `lumen worktree settings --branch-prefix`.
