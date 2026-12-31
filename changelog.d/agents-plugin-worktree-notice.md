section: Fixed

- Plugins that declare `on_worktree_created` are told about each new worktree, whether the app, a task across projects, an automation, a bot, an orchestration or `lumen worktree` made it. The hook was accepted and never delivered.
