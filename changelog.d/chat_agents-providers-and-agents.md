section: Added

- Apps started from the Dock, Finder or a launcher take the login shell's `PATH` and provider variables, so CLIs, `gh` and exported keys are found.
- Model lists come from the installed Claude Code and Codex CLIs and from ACP agents, any model id can be typed, and the context meter uses the window the agent reports.
- An OpenAI-compatible provider (base URL and key), and `OLLAMA_HOST` or a saved address for Ollama.
- Keys saved in Settings > AI Accounts are read without `LUMEN_PROVIDER_CONFIG`.
- Agent slash commands pass through to the agent and appear in the suggestions.
- Claude Code subagents are grouped under their task and can be stopped one by one.
- Claude usage limits read the macOS Keychain and follow the chosen managed account, and say why when unavailable.
- HTTP MCP servers can be signed in to from Settings; every agent uses the token.
