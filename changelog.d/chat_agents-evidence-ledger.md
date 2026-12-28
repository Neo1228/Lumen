section: Added

- A record per chat of prompts, commands, exit statuses, file changes, approvals, test results, models and costs, kept on this computer with secrets masked. `/evidence` shows it and exports it.
- A note under a reply that says tests pass, the build succeeds, lint is clean, or it committed or pushed, when the record shows no such run, a failed one, or edits made afterwards.
- Cheaper models for exploration subagents, context summaries and commit messages, off by default. When the cheaper model fails, the chat's model takes over.
- `lumen-costbench` measures cost per successful task, with an A/A baseline, cold and warm cache runs, and failed runs included.
