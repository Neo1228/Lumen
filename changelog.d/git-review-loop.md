section: Added

- Failing checks, review threads, merge conflicts and issues can be sent to the workspace's agent (terminal CLI or chat); review notes are queued while a turn runs.
- Linear and Jira issues open inside Lumen; a workspace started from one carries the description and comments and keeps the link.
- **Draft with AI** in the Create pull request dialog.
- GitHub Enterprise and self-managed GitLab on custom domains, including SSH aliases.
- Every worktree gets its own port block and `LUMEN_*` variables; project variables (shared or local) and a `runScript` with Run/Stop on the workspace card.
- New workspaces fetch the base by default and say how far a local base is behind; cards warn when worktrees change the same files.
- Optional auto-archive of workspaces whose pull request ended.
- Quitting asks before it stops a running agent turn.
