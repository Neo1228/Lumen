# lumen-provider

Multi-provider LLM transport for Lumen: OpenAI-compatible SSE (OpenGateway), Anthropic Messages, Gemini generateContent, the native agent harness, Codex CLI, Claude Code CLI and Ollama.

## Public surface

- `ProviderRegistry`, `ModelSpec`, `HarnessMode`, `Effort`, `Role`
- `ChatRequest`, `ChatMessage`, `ImageAttachment`, `ChatEvent`, `ToolActivity`, `ApprovalDecision`
- `attachment_from_bytes`, `attachment_from_path`, `base64_encode`
- `todo::{TodoItem, TodoStatus, read_todos, save_todos}`
- MCP resources and prompts: `list_mcp_resources`, `read_mcp_resource`, `list_mcp_prompts`, `get_mcp_prompt`, `map_prompt_arguments`
- Config: `DataDirEnv`, `lumen_data_dir`, `lumen_data_dir_for`, `config_problems`
- MCP: `McpConfig`, `parse_mcp_config`, `load_mcp_config_from_paths`, workspace trust helpers, resources and prompts
- `run_shell_bounded`, `run_user_shell_bounded`, `ProviderError`

Providers read keys from `ANTHROPIC_API_KEY`/`ANTHROPIC_API_KEYS`, `GEMINI_API_KEY`/`GEMINI_API_KEYS`, `LUMEN_PROVIDER_CONFIG` sections `anthropic` and `gemini`, and `~/.omp/agent/.env`. Built-in tools include `web_fetch` (strict SSRF policy) and `todo` (`.lumen/todos.json`).

## Dependencies

`lumen-common`, `serde`, `serde_json`, `thiserror`, `ureq`; dev: `lumen-core`. Also `lumen-computer`, `lumen-integrations`, `lumen-workspace`.

## Test

```sh
cargo test -p lumen-provider
```

## Status

Stable; streams events into `lumen-state`.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
