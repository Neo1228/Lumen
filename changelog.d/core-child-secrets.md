section: Fixed

- Workspace hooks, automations, debug adapters, notebook kernels and orchestration checks and agents no longer inherit Lumen's own secrets (the agent hook token, the askpass channel, the remote password, the Gitea token and the update-signing key) from the app's environment.
- Language servers, formatters, diagnostics commands, Mermaid and PDF helpers no longer receive Lumen's own credentials.
