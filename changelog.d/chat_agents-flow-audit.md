section: Fixed

- A queued follow-up runs in its own chat and folder, and the view does not move.
- New session, fork and New workspace no longer stop a running turn. A window still runs one chat turn at a time; further prompts wait in the queue.
- "Create more" keeps the prompt: each new worktree gets its own chat or terminal agent.
- Approval, status, failure notices and usage name the running turn's folder and chat.
- Stop holds queued messages, and a stopped reply offers Retry. A full queue refuses new items instead of dropping the oldest.
- Review notes count as sent only when their turn starts.
- Clean up locks worktrees in use and no longer calls a branch with no commits merged.
- Abort and Skip ask first. Create pull request warns about uncommitted files, conflicts and empty branches.
- Finished pull request checks raise a notification.
- The New workspace agent field lists Lumen chat, installed CLIs and Blank Terminal.
- A failed request is never resent to another model. Tool-capable models are the default, and configured model lists replace the built-in ones.
- A rejected key is named, the key field is masked and scrolled into view, and a signed-out CLI offers Sign in.
- A restored agent tab keeps its name and offers Resume. The Projects "+" offers Add project.
