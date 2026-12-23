section: Fixed

- On Windows, creating a git worktree, running setup and lifecycle hooks, and shell commands in a project no longer fail or run in `C:\Windows` because of a `\\?\` path.
- A failed git worktree command reports git's error instead of its progress message.
- `lumen remote --stdio` reports paths outside the workspace as escaping it, whether or not they exist, and does not contact a network share named in such a path.
- Agent and language server install commands shown on Windows are ones PowerShell can run.
