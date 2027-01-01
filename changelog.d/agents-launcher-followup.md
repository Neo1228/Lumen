section: Fixed
- Lumen starts agents through a private copy of itself in the home folder, so an agent can no longer replace the launcher of a build inside its workspace.
- MCP servers and workspace hooks also start without the terminal, and the refusal of a password question is translated.
- A window opened by an agent can ask for passwords again.
- A gate or agent command that cannot start is no longer counted as failed work, and a provider turn that finished just before a stop is not run again.
- A refused worktree creation no longer leaves its new branch behind.
