section: Security

- Workspace hooks can now gate agents: `on_pre_tool_use` denies or requires your approval of a tool call, `on_post_tool_use` reports failed checks to the agent and `on_stop` keeps a turn from finishing until a check passes. Blocking hooks fail closed, only trusted workspaces run them, and subagents and unattended runs are held to them.
- An always-allowed command is now bound to the workspace scripts it runs, the folder's variables and its network destinations; a change asks again. Settings → Repository lists the entries and revokes them.
- A tool call that changes hook, trust or saved-approval files is undone unless you approve the change.
- While the command sandbox is on, gate hooks run under it and fail if it cannot be enforced; `"sandbox": false` on a hook entry opts it out, and the trust review lists every such command.
