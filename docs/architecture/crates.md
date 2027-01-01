# Crate layout

The workspace contains 30 members from `Cargo.toml`. Rust edition 2024, MSRV 1.100, version 0.1.0, `publish = false`. Dependencies point strictly downward.

## Dependency graph

Workspace-internal edges extracted from `cargo metadata --offline --no-deps --format-version 1`.

The graph is split by the crate that declares the dependency, so each part stays readable. Together the parts show every edge; an arrow points from a crate to the crate it depends on.

### Desktop app

```mermaid
flowchart LR
  APP["lumen"]
  HISTORY["lumen-agent-history"]
  CLI["lumen-cli"]
  COMPUTER["lumen-computer"]
  CORE["lumen-core"]
  EDIT["lumen-editor"]
  FW["lumen-framework"]
  INT["lumen-integrations"]
  PLATFORM["lumen-platform"]
  PROV["lumen-provider"]
  REN["lumen-render"]
  STATE["lumen-state"]
  I18N["lumen-i18n"]
  TERM["lumen-terminal"]
  APP --> HISTORY
  APP --> CLI
  APP --> COMPUTER
  APP --> CORE
  APP --> EDIT
  APP --> FW
  APP --> INT
  APP --> PLATFORM
  APP --> PROV
  APP --> REN
  APP --> STATE
  APP --> I18N
  APP --> TERM
```

### Application state

```mermaid
flowchart LR
  STATE["lumen-state"]
  HISTORY["lumen-agent-history"]
  AGENTS["lumen-agents"]
  BOTS["lumen-bots"]
  COMMON["lumen-common"]
  COMP["lumen-companion"]
  COMPUTER["lumen-computer"]
  CORE["lumen-core"]
  EDIT["lumen-editor"]
  I18N["lumen-i18n"]
  INPUT["lumen-input"]
  INT["lumen-integrations"]
  ORCH["lumen-orchestration"]
  PLATFORM["lumen-platform"]
  PROV["lumen-provider"]
  SHARE["lumen-share"]
  TERM["lumen-terminal"]
  WS["lumen-workspace"]
  STATUS["lumen-agent-status"]
  GIT["lumen-git"]
  STORE["lumen-store"]
  KEYMAP["lumen-keymap"]
  DICT["lumen-dictation"]
  DOCS["lumen-documents"]
  STATE --> HISTORY
  STATE --> AGENTS
  STATE --> BOTS
  STATE --> COMMON
  STATE --> COMP
  STATE --> COMPUTER
  STATE --> CORE
  STATE --> EDIT
  STATE --> I18N
  STATE --> INPUT
  STATE --> INT
  STATE --> ORCH
  STATE --> PLATFORM
  STATE --> PROV
  STATE --> SHARE
  STATE --> TERM
  STATE --> WS
  STATE --> STATUS
  STATE --> GIT
  STATE --> STORE
  STATE --> KEYMAP
  STATE --> DICT
  STATE --> DOCS
```

### Focused state libraries

```mermaid
flowchart LR
  STATUS["lumen-agent-status"]
  AGENTS["lumen-agents"]
  GIT["lumen-git"]
  STORE["lumen-store"]
  KEYMAP["lumen-keymap"]
  DICT["lumen-dictation"]
  DOCS["lumen-documents"]
  COMMON["lumen-common"]
  CORE["lumen-core"]
  EDIT["lumen-editor"]
  I18N["lumen-i18n"]
  INPUT["lumen-input"]
  PROV["lumen-provider"]
  STATUS --> COMMON
  STATUS --> CORE
  STATUS --> I18N
  STATUS --> AGENTS
  GIT --> COMMON
  GIT --> CORE
  GIT --> EDIT
  GIT --> I18N
  STORE --> CORE
  KEYMAP --> CORE
  KEYMAP --> I18N
  KEYMAP --> INPUT
  DICT --> COMMON
  DICT --> CORE
  DICT --> I18N
  DICT --> PROV
  DOCS --> COMMON
```

### Command line, companion, bots, orchestration and providers

```mermaid
flowchart LR
  CLI["lumen-cli"]
  COMP["lumen-companion"]
  CORE["lumen-core"]
  ORCH["lumen-orchestration"]
  PLATFORM["lumen-platform"]
  PROV["lumen-provider"]
  REMOTE["lumen-remote"]
  STATE["lumen-state"]
  WS["lumen-workspace"]
  COMMON["lumen-common"]
  INT["lumen-integrations"]
  SHARE["lumen-share"]
  BOTS["lumen-bots"]
  AGENTS["lumen-agents"]
  COMPUTER["lumen-computer"]
  I18N["lumen-i18n"]
  CLI --> COMP
  CLI --> CORE
  CLI --> ORCH
  CLI --> PLATFORM
  CLI --> PROV
  CLI --> REMOTE
  CLI --> STATE
  CLI --> WS
  CLI --> COMMON
  CLI --> INT
  COMP --> CORE
  COMP --> SHARE
  COMP --> COMMON
  COMP --> PLATFORM
  BOTS --> COMMON
  BOTS --> CORE
  BOTS --> INT
  BOTS --> PROV
  BOTS --> WS
  REMOTE --> COMMON
  ORCH --> SHARE
  ORCH --> WS
  ORCH --> COMMON
  ORCH --> CORE
  PROV --> AGENTS
  PROV --> COMMON
  PROV --> COMPUTER
  PROV --> INT
  PROV --> WS
  PROV --> CORE
  PROV --> I18N
  ORCH --> AGENTS
```

### UI framework

```mermaid
flowchart TB
  REN["lumen-render"]
  UI["lumen-ui"]
  FW["lumen-framework"]
  INPUT["lumen-input"]
  FW --> INPUT
  FW --> REN
  FW --> UI
  REN --> INPUT
  REN --> UI
  UI --> INPUT
```

### Shared libraries

```mermaid
flowchart LR
  HISTORY["lumen-agent-history"]
  COMMON["lumen-common"]
  CORE["lumen-core"]
  AGENTS["lumen-agents"]
  EDIT["lumen-editor"]
  INT["lumen-integrations"]
  GIT["lumen-git"]
  PLATFORM["lumen-platform"]
  SHARE["lumen-share"]
  TERM["lumen-terminal"]
  WS["lumen-workspace"]
  COMPUTER["lumen-computer"]
  I18N["lumen-i18n"]
  INPUT["lumen-input"]
  HISTORY --> COMMON
  HISTORY --> CORE
  AGENTS --> CORE
  AGENTS --> COMMON
  CORE --> COMMON
  EDIT --> COMMON
  EDIT --> CORE
  INT --> COMMON
  INT --> CORE
  PLATFORM --> COMMON
  PLATFORM --> CORE
  SHARE --> COMMON
  SHARE --> CORE
  TERM --> COMMON
  TERM --> CORE
  WS --> COMMON
  WS --> CORE
  WS --> EDIT
  WS --> I18N
  EDIT --> I18N
  EDIT --> INPUT
  INT --> GIT
  INT --> I18N
  INT --> INPUT
  PLATFORM --> I18N
  TERM --> I18N
  COMPUTER --> COMMON
```

Dev-dependencies are omitted; several crates reference each other only in tests.

## Crate responsibilities

| Crate | Directory | Responsibility | Key modules |
| --- | --- | --- | --- |
| `lumen-common` | `crates/common` | Neutral leaf: process helpers, limited helper processes, `ToolStatus`, trust store, URL policy, hashing, secret storage (OS credential stores and a `0600` file fallback), POSIX script runs and shell quoting, the shared outbound HTTP proxy for every `ureq` agent | `proc`, `isolate`, `trust`, `url_policy`, `tool_status`, `hash`, `secrets`, `net_proxy` |
| `lumen-i18n` | `crates/lumen-i18n` | Localised message catalog: frozen base catalog, ten locale overlays, per-owner message parts, argument, plural, number and relative-time formatting; rendering in the current language with plugin language packs, per-OS key names and translated lower-crate errors. No Lumen dependencies | `catalog`, `parts`, `tr`, `error_text`, `language`, `format` |
| `lumen-input` | `crates/input` | Input and host-service contracts: `KeyInput`, `Chord`, `PointerDown`, `WindowCommand`, `Clipboard`, `TextMeasure`, measure cache, chord text (parse, canonical form, display) | `lib.rs`, `chord` |
| `lumen-ui` | `crates/ui` | No GPU or window dependency: keyed `El` tree, flex/absolute/anchor layout, springs, scroll, hit testing, scene, access info, text field | `el`, `layout`, `runtime`, `scene`, `scroll`, `style`, `text_field` |
| `lumen-render` | `crates/render` | Window-free wgpu renderer: instanced SDF rects, two-pass glass backdrop, cosmic-text/glyphon shaping, glyph atlas, SVG raster, headless PNG | `renderer`, `fonts`, `svg_icon`, `text`, `headless` |
| `lumen-framework` | `crates/framework` | winit/wgpu window host, input/keys/pointer/wheel/IME, AccessKit bridge, headless CLI (`--snap`, `--tree`, `--script`, `--a11y`), public facade | `app`, `window`, `accessibility`, `headless`, `options` |
| `lumen-core` | `crates/lumen-core` | Pure Lumen model and utilities: sessions/merge/fingerprint, markdown, text field, dock and tabs, layout constants, path constants, file utils, jobs, editor and terminal preference values | `session`, `prefs`, `markdown`, `textfield`, `tabs`, `dock`, `fsutil`, `paths`, `jobs`, `branch` |
| `lumen-terminal` | `crates/lumen-terminal` | PTY session (`portable-pty`) and screen model (`alacritty_terminal`), terminal snapshot store | `terminal`, `terminal_store` |
| `lumen-editor` | `crates/lumen-editor` | Editor buffer, Vim engine, syntax highlighting, LSP client, DAP client, formatter runner, diagnostics parsing, line-to-line lexical state, line metrics, debug launch files and breakpoints, editor settings import | `editor`, `code_scan`, `vim`, `lsp`, `dap`, `diagnostics` |
| `lumen-workspace` | `crates/lumen-workspace` | Quick Open index, git worktree projects, hooks, plugins (manifest-hash trust), automation schedules | `quick`, `projects`, `hooks`, `plugins`, `automations`, `worktree` |
| `lumen-integrations` | `crates/lumen-integrations` | GitHub/GitLab/Bitbucket/Azure DevOps/Gitea/Linear/Jira integrations (account book, REST clients, OAuth device and PKCE flows, ADF), Chrome DevTools Protocol browser client, issue/PR linking, keep-awake | `forge`, `accounts`, `connect`, `oauth`, `rest`, `browser`, `keepawake`, `http` |
| `lumen-share` | `crates/lumen-share` | Local-first sharing: redacted `.lumenshare` bundles, file export, companion links, GitHub secret gists, SigV4 S3 upload, trusted skill import with provenance | `bundle`, `redact`, `sigv4`, `destinations`, `skills`, `store` |
| `lumen-computer` | `crates/lumen-computer` | Desktop computer use through helper processes: screenshots, pointer and keyboard input, coordinate scaling, blocked shortcuts, permission onboarding and policy switches (no `unsafe`, no FFI) | `action`, `backend`, `policy`, `settings` |
| `lumen-bots` | `crates/lumen-bots` | Bots: records, home folders, memory and model tidy, items board, group rooms, PR watch, webhook inbox, workspace cleanup, templates (English and Korean skills), Telegram/Slack/Discord connectors, schedules and hermetic fake servers (`test-support`) | `connector`, `manager`, `host`, `templates`, `items`, `rooms`, `prwatch`, `webhooks`, `cleanup`, `mcp`, `fakes` |
| `lumen-companion` | `crates/lumen-companion` | Companion PWA server (HTTP/HTTPS with local CA), pairing and device tokens, CLI queue files, desktop snapshot, signed bot webhook ingress | `pwa`, `cli_queue`, `companion` |
| `lumen-provider` | `crates/lumen-provider` | Multi-provider adapters (OpenGateway, Lumen Native harness, Codex CLI, Claude CLI, Ollama), model catalog, token counting and tokenizer vocabularies, SSE/JSONL parsing, MCP client, built-in tools, the approval policy (mode, high-risk calls, saved rules) | `registry`, `approval_risk`, `approval_rules`, `openai`, `native`, `claude`, `codex`, `ollama`, `mcp`, `config`, `tokens` |
| `lumen-orchestration` | `crates/lumen-orchestration` | Multi-agent orchestration: task DAG validation and deterministic scheduling, per-task git worktree dispatch of agent CLIs, tests/review gates, retries/timeouts, JSONL event store with replay recovery, mailbox and loopback HTTP API, MCP stdio tool surface | `model`, `graph`, `store`, `decompose`, `agent`, `runtime`, `server`, `mcp` |
| `lumen-state` | `crates/lumen-state` | `State` hub: chat turns, sessions/tabs/dock, slash commands, keymap, editor/terminal/files/LSP/DAP/git/agents, approvals, inbox, persistence, job slots | `lib`, `tick`, `persist`, `slash`, `keymap`, `input`, `files`, `git`, `editor`, `terminal`, `agents`, `approvals`, `settings` |
| `lumen-agent-status` | `crates/lumen-agent-status` | Agent status: hook installation and reception, payload normalisation, status store; one `AgentHooks` row per agent | `agents`, `install`, `store`, `normalize`, `hook_server`, `scripts` |
| `lumen-git` | `crates/lumen-git` | Git reads, diff model, conflicts, line authorship | `scm`, `diff`, `authorship`, `conflict`, `status` |
| `lumen-store` | `crates/lumen-store` | Session-store IO: streamed snapshot encoding and purge scrubbing; record types stay with their owners | `stream`, `scrub` |
| `lumen-keymap` | `crates/lumen-keymap` | Action table, chord resolution, `keybindings.json`, menu keys, hold-to-talk shortcuts | `table`, `keymap`, `hold_key`, `menu_nav` |
| `lumen-dictation` | `crates/lumen-dictation` | Microphone capture, voice activity detection, WAV, recorder detection, transcription worker | `worker`, `native`, `detect`, `vad`, `wav` |
| `lumen-documents` | `crates/lumen-documents` | SVG files and PDF pages, drawn in a helper process that the system limits | `helper`, `work`, `wire`, `svg`, `pdf`, `fonts` |
| `lumen-agent-history` | `crates/lumen-agent-history` | Read-only scanners for external agent CLI session history and usage, bounded search index, token/cost rollups and rate-limit readers | `scanners`, `index`, `usage`, `pricing`, `ratelimit`, `transcript` |
| `lumen-agents` | `crates/lumen-agents` | Agent CLI catalog (47 launch modes as const data), PATH detection, launch planning, composer readiness, folder-trust writers, failure classification, hibernation planner, install/update command plans, latest-release lookup, ACP registry, pins of started agent programs | `catalog`, `detect`, `launch`, `ready`, `trust`, `failure`, `sleep`, `maintain`, `release`, `registry`, `pins` |
| `lumen-cli` | `crates/lumen-cli` | Headless subcommands (`status`, `sessions`, `ask`, `session send`, `file open`, `open`, `workspaces`, `approvals`, `ipc`, `mcp serve`, `update`, `telemetry`, `crash`, `worktree`, `remote`, `companion`, `serve`, `completions`) and SSH REPL | `cli`, `remote` |
| `lumen-platform` | `crates/lumen-platform` | Signed self-updater, opt-in telemetry, crash reports, local control endpoint (IPC), MCP server mode and mobile emulator control (`xcrun simctl`, `adb`) behind `lumen emulator` | `updater`, `telemetry`, `crash`, `ipc`, `mcp`, `http`, `emulator` |
| `lumen-remote` | `crates/remote` | russh SSH server: host key, password, `authorized_keys`, channel output queue | `server`, `auth`, `files` |
| `lumen` | `apps/lumen` | Desktop app: CLI dispatch, `AppSpec` wiring, view, theme, icons | `main.rs`, `view/`, `theme_tokens.rs`, `icons.rs` |

## Layering rules

1. Dependencies point down only. UI crates (`lumen-ui`, `lumen-render`, `lumen-framework`, `lumen-input`) never depend on `lumen-*` domain crates.
2. `lumen-provider` depends on `lumen-agents`, `lumen-common`, `lumen-core`, `lumen-i18n`, `lumen-workspace`, `lumen-computer` (desktop helper process controller) and `lumen-integrations` (CDP browser client for the agent browser tools). Tool status and process helpers live in `lumen-common` and are re-exported by `lumen-core`.
3. `lumen-state` does not depend on `lumen-framework`, so state test binaries link neither winit nor wgpu nor accesskit. `apps/lumen/src/main.rs` wires framework hooks.
4. Only `lumen-state` and `lumen-cli` read `State`. Fields are private; the view uses borrowed views (`reads.rs`), getters, and intent methods.
5. `lumen-cli` exposes `dispatch(&[String]) -> Option<i32>` and `help_text()`. The `ssh` feature (on by default) gates `lumen-remote` and `lumen remote`.
6. The `lumen-state` `test-support` feature adds `State::raw`, `apply_scene`, and `seed_*` hooks for view tests. Normal builds exclude it.
7. `scripts/ci/arch_check.sh` enforces rule 1, the graph above and the member count. Only `lumen-cli` and the app may depend on `lumen-state`. `lumen-common`, `lumen-input` and `lumen-i18n` are leaves. `lumen-ui` may use only `lumen-input`.
8. Denied chains, direct or transitive: `lumen-git` must not reach `lumen-provider` or `lumen-state`. `lumen-agent-status` must not reach `lumen-terminal`, `lumen-provider` or `lumen-state`. `lumen-store` must not reach `lumen-state`, `lumen-workspace`, `lumen-editor`, `lumen-terminal`, `lumen-provider`, `lumen-companion`, `lumen-platform`, `lumen-integrations` or `lumen-agent-status`.
9. Prefer `pub(crate)` or `pub(super)` inside a crate. Keep only items other crates use as `pub`.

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
| `lumen-cli` | `ssh` | on | Enables `lumen remote` and the `lumen-remote` dependency (russh) |
| `lumen` | `ssh` | on | Forwards `lumen-cli/ssh`. `--no-default-features` speeds up cold builds |
| `lumen-state` | `test-support` | off | View golden-test hooks |

Without `ssh`, `lumen remote` prints that the build has no ssh support and exits with code 2.
