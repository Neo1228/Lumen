# lumen-provider

Multi-provider LLM transport for Lumen: OpenAI-compatible SSE (OpenGateway), the native agent harness, Codex CLI, Claude Code CLI and Ollama.

## Public surface

- `ProviderRegistry`, `ModelSpec`, `HarnessMode`, `Effort`, `Role`
- `ChatRequest`, `ChatMessage`, `ChatEvent`, `ToolActivity`, `ApprovalDecision`
- Config: `DataDirEnv`, `lumen_data_dir`, `lumen_data_dir_for`, `config_problems`
- MCP: `McpConfig`, `parse_mcp_config`, `load_mcp_config_from_paths`, workspace trust helpers
- `run_shell_bounded`, `run_user_shell_bounded`, `ProviderError`

## Dependencies

`lumen-common`, `serde`, `serde_json`, `thiserror`, `ureq`; dev: `lumen-core`.

## Test

```sh
cargo test -p lumen-provider
```

## Status

Stable; streams events into `lumen-state`.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
