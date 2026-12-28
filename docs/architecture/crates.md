# Crate layout

The workspace contains 27 members from `Cargo.toml`. Rust edition 2024, MSRV 1.100, version 0.1.0, `publish = false`. Dependencies point strictly downward.

## Dependency graph

Workspace-internal edges extracted from `cargo metadata --offline --no-deps --format-version 1`.

```mermaid
flowchart BT
  APP["lumen"] --> HISTORY
  APP["lumen"] --> CLI
  APP["lumen"] --> COMPUTER
  APP["lumen"] --> CORE
  APP["lumen"] --> EDIT
  APP["lumen"] --> FW
  APP["lumen"] --> INT
  APP["lumen"] --> PLATFORM
  APP["lumen"] --> PROV
  APP["lumen"] --> REN
  APP["lumen"] --> STATE
  APP["lumen"] --> TERM
  CONSOLE["lumen-agent-console"] --> ACORE
  CONSOLE["lumen-agent-console"] --> ART
  CONSOLE["lumen-agent-console"] --> REN
  CONSOLE["lumen-agent-console"] --> UI
  HISTORY["lumen-agent-history"] --> COMMON
  HISTORY["lumen-agent-history"] --> CORE
  APOL["lumen-agent-policy"] --> ACORE
  ART["lumen-agent-runtime"] --> ACORE
  ART["lumen-agent-runtime"] --> APOL
  AGENTS["lumen-agents"] --> CORE
  BOTS["lumen-bots"] --> COMMON
  BOTS["lumen-bots"] --> CORE
  BOTS["lumen-bots"] --> INT
  BOTS["lumen-bots"] --> PROV
  BOTS["lumen-bots"] --> WS
  CLI["lumen-cli"] --> COMP
  CLI["lumen-cli"] --> CORE
  CLI["lumen-cli"] --> ORCH
  CLI["lumen-cli"] --> PLATFORM
  CLI["lumen-cli"] --> PROV
  CLI["lumen-cli"] --> REMOTE
  CLI["lumen-cli"] --> STATE
  CLI["lumen-cli"] --> WS
  COMP["lumen-companion"] --> CORE
  COMP["lumen-companion"] --> SHARE
  CORE["lumen-core"] --> COMMON
  EDIT["lumen-editor"] --> CORE
  FW["lumen-framework"] --> INPUT
  FW["lumen-framework"] --> REN
  FW["lumen-framework"] --> UI
  INT["lumen-integrations"] --> COMMON
  INT["lumen-integrations"] --> CORE
  ORCH["lumen-orchestration"] --> WS
  PLATFORM["lumen-platform"] --> COMMON
  PLATFORM["lumen-platform"] --> CORE
  PROV["lumen-provider"] --> AGENTS
  PROV["lumen-provider"] --> COMMON
  PROV["lumen-provider"] --> COMPUTER
  PROV["lumen-provider"] --> INT
  REN["lumen-render"] --> INPUT
  REN["lumen-render"] --> UI
  SHARE["lumen-share"] --> COMMON
  SHARE["lumen-share"] --> CORE
  STATE["lumen-state"] --> HISTORY
  STATE["lumen-state"] --> AGENTS
  STATE["lumen-state"] --> BOTS
  STATE["lumen-state"] --> COMMON
  STATE["lumen-state"] --> COMP
  STATE["lumen-state"] --> COMPUTER
  STATE["lumen-state"] --> CORE
  STATE["lumen-state"] --> EDIT
  STATE["lumen-state"] --> INPUT
  STATE["lumen-state"] --> INT
  STATE["lumen-state"] --> ORCH
  STATE["lumen-state"] --> PLATFORM
  STATE["lumen-state"] --> PROV
  STATE["lumen-state"] --> SHARE
  STATE["lumen-state"] --> TERM
  STATE["lumen-state"] --> WS
  TERM["lumen-terminal"] --> CORE
  UI["lumen-ui"] --> INPUT
  WS["lumen-workspace"] --> COMMON
  WS["lumen-workspace"] --> CORE
  WS["lumen-workspace"] --> EDIT
  COMMON["lumen-common"]
  INPUT["lumen-input"]
  ACORE["lumen-agent-core"]
  REMOTE["lumen-remote"]
  COMPUTER["lumen-computer"] --> COMMON
  AGENTS["lumen-agents"] --> COMMON
  CLI["lumen-cli"] --> COMMON
  CLI["lumen-cli"] --> INT
  COMP["lumen-companion"] --> COMMON
  COMP["lumen-companion"] --> PLATFORM
  ORCH["lumen-orchestration"] --> COMMON
  ORCH["lumen-orchestration"] --> CORE
  PROV["lumen-provider"] --> WS
```

Dev-dependencies are omitted; several crates reference each other only in tests.

## Crate responsibilities

| Crate | Directory | Responsibility | Key modules |
| --- | --- | --- | --- |
| `lumen-common` | `crates/common` | Neutral leaf: process helpers, `ToolStatus`, trust store, URL policy, hashing, secret storage (OS credential stores and a `0600` file fallback), the shared outbound HTTP proxy for every `ureq` agent | `proc`, `trust`, `url_policy`, `tool_status`, `hash`, `secrets`, `net_proxy` |
| `lumen-input` | `crates/input` | Input and host-service contracts: `KeyInput`, `Chord`, `PointerDown`, `WindowCommand`, `Clipboard`, `TextMeasure`, measure cache | `lib.rs` |
| `lumen-agent-core` | `crates/agent-core` | Shared platform types: workspace, agent spec, tool call, policy decision, run status, cost unit | `lib.rs` |
| `lumen-agent-policy` | `crates/agent-policy` | Pure default-deny policy engine: path scope, blocked paths, egress host allowlist, secret redaction | `lib.rs` |
| `lumen-agent-runtime` | `crates/agent-runtime` | Deterministic scripted harness, sandbox scope checks, approval consumption, trace and cost, emergency stop | `harness`, `sandbox`, `lib` |
| `lumen-ui` | `crates/ui` | No GPU or window dependency: keyed `El` tree, flex/absolute/anchor layout, springs, scroll, hit testing, scene, access info, text field | `el`, `layout`, `runtime`, `scene`, `scroll`, `style`, `text_field` |
| `lumen-render` | `crates/render` | Window-free wgpu renderer: instanced SDF rects, two-pass glass backdrop, cosmic-text/glyphon shaping, glyph atlas, SVG raster, headless PNG | `renderer`, `fonts`, `svg_icon`, `text`, `headless` |
| `lumen-framework` | `crates/framework` | winit/wgpu window host, input/keys/pointer/wheel/IME, AccessKit bridge, headless CLI (`--snap`, `--tree`, `--script`, `--a11y`), public facade | `app`, `window`, `accessibility`, `headless`, `options` |
| `lumen-core` | `crates/lumen-core` | Pure Lumen model and utilities: sessions/merge/fingerprint, markdown, text field, dock and tabs, layout constants, path constants, file utils, jobs | `session`, `markdown`, `textfield`, `tabs`, `dock`, `fsutil`, `paths`, `jobs`, `branch` |
| `lumen-terminal` | `crates/lumen-terminal` | PTY session (`portable-pty`) and screen model (`alacritty_terminal`), terminal snapshot store | `terminal`, `terminal_store` |
| `lumen-editor` | `crates/lumen-editor` | Editor buffer, Vim engine, syntax highlighting, LSP client, DAP client, formatter runner, diagnostics parsing | `editor`, `vim`, `lsp`, `dap`, `diagnostics` |
| `lumen-workspace` | `crates/lumen-workspace` | Quick Open index, git worktree projects, hooks, plugins (manifest-hash trust), automation schedules | `quick`, `projects`, `hooks`, `plugins`, `automations`, `worktree` |
| `lumen-integrations` | `crates/lumen-integrations` | GitHub/GitLab/Bitbucket/Azure DevOps/Gitea/Linear/Jira integrations (account book, REST clients, OAuth device and PKCE flows, ADF), Chrome DevTools Protocol browser client, keep-awake | `forge`, `accounts`, `connect`, `oauth`, `rest`, `browser`, `keepawake`, `http` |
| `lumen-share` | `crates/lumen-share` | Local-first sharing: redacted `.lumenshare` bundles, file export, companion links, GitHub secret gists, SigV4 S3 upload, trusted skill import with provenance | `bundle`, `redact`, `sigv4`, `destinations`, `skills`, `store` |
| `lumen-computer` | `crates/lumen-computer` | Desktop computer use through helper processes: screenshots, pointer and keyboard input, coordinate scaling, blocked shortcuts, permission onboarding and policy switches (no `unsafe`, no FFI) | `action`, `backend`, `policy`, `settings` |
| `lumen-bots` | `crates/lumen-bots` | Bots: records, home folders, memory and model tidy, items board, group rooms, PR watch, webhook inbox, workspace cleanup, templates (English and Korean skills), Telegram/Slack/Discord connectors, schedules and hermetic fake servers (`test-support`) | `connector`, `manager`, `host`, `templates`, `items`, `rooms`, `prwatch`, `webhooks`, `cleanup`, `mcp`, `fakes` |
| `lumen-companion` | `crates/lumen-companion` | Companion PWA server (HTTP/HTTPS with local CA), pairing and device tokens, CLI queue files, desktop snapshot, signed bot webhook ingress | `pwa`, `cli_queue`, `companion` |
| `lumen-provider` | `crates/lumen-provider` | Multi-provider adapters (OpenGateway, Lumen Native harness, Codex CLI, Claude CLI, Ollama), model catalog, token counting and tokenizer vocabularies, SSE/JSONL parsing, MCP client, built-in tools | `registry`, `openai`, `native`, `claude`, `codex`, `ollama`, `mcp`, `config`, `tokens` |
| `lumen-orchestration` | `crates/lumen-orchestration` | Multi-agent orchestration: task DAG validation and deterministic scheduling, per-task git worktree dispatch of agent CLIs, tests/review gates, retries/timeouts, JSONL event store with replay recovery, mailbox and loopback HTTP API, MCP stdio tool surface | `model`, `graph`, `store`, `decompose`, `agent`, `runtime`, `server`, `mcp` |
| `lumen-state` | `crates/lumen-state` | `State` hub: chat turns, sessions/tabs/dock, slash commands, keymap, editor/terminal/files/LSP/DAP/git/agents, approvals, inbox, persistence, job slots | `lib`, `tick`, `persist`, `slash`, `keymap`, `input`, `files`, `git`, `editor`, `terminal`, `agents`, `approvals`, `settings` |
| `lumen-agent-history` | `crates/lumen-agent-history` | Read-only scanners for external agent CLI session history and usage, bounded search index, token/cost rollups and rate-limit readers | `scanners`, `index`, `usage`, `pricing`, `ratelimit`, `transcript` |
| `lumen-agents` | `crates/lumen-agents` | Agent CLI catalog (47 launch modes as const data), PATH detection, launch planning, composer readiness, folder-trust writers, failure classification, hibernation planner, install/update command plans, latest-release lookup, ACP registry, pins of started agent programs | `catalog`, `detect`, `launch`, `ready`, `trust`, `failure`, `sleep`, `maintain`, `release`, `registry`, `pins` |
| `lumen-cli` | `crates/lumen-cli` | Headless subcommands (`status`, `sessions`, `ask`, `session send`, `file open`, `open`, `workspaces`, `approvals`, `ipc`, `mcp serve`, `update`, `telemetry`, `crash`, `worktree`, `remote`, `companion`, `serve`, `completions`) and SSH REPL | `cli`, `remote` |
| `lumen-platform` | `crates/lumen-platform` | Signed self-updater, opt-in telemetry, crash reports, local control endpoint (IPC), MCP server mode and mobile emulator control (`xcrun simctl`, `adb`) behind `lumen emulator` | `updater`, `telemetry`, `crash`, `ipc`, `mcp`, `http`, `emulator` |
| `lumen-remote` | `crates/remote` | russh SSH server: host key, password, `authorized_keys`, channel output queue | `server`, `auth`, `files` |
| `lumen-agent-console` | `apps/agent-console` | Agent platform console app: policy, approvals, cost, run observation | `src` |
| `lumen` | `apps/lumen` | Desktop app: CLI dispatch, `AppSpec` wiring, view, theme, icons | `main.rs`, `view/`, `theme_tokens.rs`, `icons.rs` |

## Layering rules

1. Dependencies point down only. UI crates (`lumen-ui`, `lumen-render`, `lumen-framework`, `lumen-input`) never depend on `lumen-*` domain crates.
2. `lumen-provider` depends on `lumen-common`, `lumen-workspace`, `lumen-computer` (desktop helper process controller) and `lumen-integrations` (CDP browser client for the agent browser tools). Tool status and process helpers live in `lumen-common` and are re-exported by `lumen-core`.
3. `lumen-state` does not depend on `lumen-framework`, so state test binaries link neither winit nor wgpu nor accesskit. `apps/lumen/src/main.rs` wires framework hooks.
4. Only `lumen-state` and `lumen-cli` read `State`. Fields are private; the view uses borrowed views (`reads.rs`), getters, and intent methods.
5. `lumen-cli` exposes `dispatch(&[String]) -> Option<i32>` and `help_text()`. The `ssh` feature (on by default) gates `lumen-remote` and `lumen remote`.
6. The `lumen-state` `test-support` feature adds `State::raw`, `apply_scene`, `seed_*`, and `prime_tooltip` hooks for view tests. Normal builds exclude it.
7. Prefer `pub(crate)` or `pub(super)` inside a crate. Keep only items other crates use as `pub`.

## State boundary

`State` exposes three kinds of surface.

| Kind | Location | Purpose |
| --- | --- | --- |
| Read views | `reads.rs` | `composer()`, `picker()`, `tab_drag()`, `settings()`, `scroll()`, `panels()`, `input()`, `inspector()`, `extensions()` — `Copy` structs of borrowed fields and scalars |
| Getters | Each module | Single facts: `sessions()`, `busy()`, `status()`, `agents()`, `tabs()`, `dock()`, `inbox()` |
| Intent methods | Each module | State changes: `toggle_sidebar`, `page_sessions`, `reload_files`, `picker_pick`, `click_composer_field` |

Headless reports live in `report.rs` (`status_json`, `status_line`, `ask_result_json`, `usage_line`, viewer remote signature and chunks). The CLI prints these instead of reading fields. Passive record structs (`AgentRun`, `InboxEntry`, `FileTreeEntry`, `ViewerState`, `PendingApproval`, `WorkspaceMeta`, ...) keep `pub` fields because the view reads them; they are constructed only inside the crate.

## Feature flags

| Crate | Feature | Default | Effect |
| --- | --- | --- | --- |
| `lumen-cli` | `ssh` | on | Enables `lumen remote` and the `lumen-remote` dependency (russh, aws-lc-sys) |
| `lumen` | `ssh` | on | Forwards `lumen-cli/ssh`. `--no-default-features` speeds up cold builds |
| `lumen-state` | `test-support` | off | View golden-test hooks |

Without `ssh`, `lumen remote` prints that the build has no ssh support and exits with code 2.
