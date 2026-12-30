section: Added

- Bot runs and provider orchestration agents keep the same evidence ledger as chats (tool calls, approvals, changed files, spend) and a restore copy of changed files. Files an agent CLI changed without reporting them are marked as changed during the turn and are never restored automatically.
- A bot working in a project or worktree can be set (`project_instructions`) to receive the project's approved instructions files and skills.
