section: Fixed
- Orchestration no longer redoes finished work after a cut-off test gate, spends a task's retries on an agent that could not start, or loses the end of a failing log.
- Creating or removing the worktrees of a run no longer runs the repository's Git hooks; your own worktrees keep them.
- One process drives an orchestration run, so a task no longer gets a second agent when the app and the command line act on it, and an agent left by a crashed driver is ended before the task runs again.
- Orchestration runs no longer start in a folder whose trust review is still open.
- Run logs stay under their size limit without reusing message ids, and a run written by a newer Lumen is read only instead of being rewritten.
