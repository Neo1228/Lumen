section: Fixed
- A budget now runs out also with agents that report no cost.
- A usage limit holds the tasks of that agent until it lifts instead of leaving an agent waiting.
- A resumed Claude Code session is no longer charged for its earlier turns again.
- Keeping a task's work never runs git with settings from a folder an agent can write.
- Creating a worktree in a large repository is no longer killed after ten seconds, and one that fails or is cancelled leaves no folder or branch behind.
- A run keeps the budget, agent kinds and limits it was started with; changing the settings no longer changes a run already started.
- Creating a worktree inside the repository no longer replaces ignore rules that are not UTF-8.
- Cancel stops a worktree that is still being made and removes it, and the dialog shows how long it has been running.
