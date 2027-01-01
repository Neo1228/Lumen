section: Fixed
- A sandboxed command could make your next `git status` run a program outside the sandbox by writing `.git/commondir`, and on macOS by moving a prepared folder into `.git/modules` or `.git/worktrees`. Both are closed; run `git worktree add` outside the sandbox.
- On Linux every sandboxed command failed once a plugin that can stop tool calls had run.
- Variables that an ACP agent sets for a sandboxed terminal now apply inside the sandbox, and its working folder is kept on Linux.
