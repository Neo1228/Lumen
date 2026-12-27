# lumen-agent-history

Read-only readers for external agent CLI session history and usage: Claude Code, Codex, OpenCode, Gemini CLI, GitHub Copilot CLI and Cursor Agent. Scanners return session metadata and Lumen `Msg` transcripts, a bounded inverted index searches titles and message text, and token/cost rollups aggregate usage by day, model, session and provider. Rate-limit readers consult the CLIs' own credential files without modifying or logging them.

Every scanner takes an explicit home directory and opens SQLite stores read-only; nothing leaves the machine.

See [the architecture guide](../../docs/architecture/crates.md) and the [sessions guide](../../docs/guide/sessions.md).

## Dependencies

`lumen-core`, `lumen-common`, `serde`, `serde_json`, `rusqlite`, `ureq`, `sha2`; dev: `lumen-core`.
