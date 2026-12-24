section: Fixed

- Removing or cleaning up a worktree now lists the git-ignored files that exist nowhere else (`.env`, local databases) and asks before it deletes them. `/worktree remove` and `lumen worktree remove` refuse without `--delete-ignored` or `--force`, and automatic bot and orchestration cleanup keeps such worktrees.
