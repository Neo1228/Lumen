section: Fixed
- Agent edits keep a file's CRLF line endings.
- An edit whose search text leaves out the indentation keeps the file's indentation.
- A background CLI agent started from a split terminal shows up in its folder's terminal.
- `/worktree remove` accepts folders with spaces in their path.
- `/export` no longer overwrites the transcript of another chat with the same title.
- Orchestration: a long run no longer outgrows its log, a crash no longer loses the next record, a late worker exit no longer overrides its report, and a failed run still collects its other agents.
- Review hosts: a branch such as `feature/12` is no longer read as pull request 12, and Gitea checks on later pages no longer read as passed.
- The first save after a crash that left a half-written journal line is no longer lost.
- Terminal pictures no longer accumulate without limit in memory.
