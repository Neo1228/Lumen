# Changelog

All notable changes to Lumen are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and dates use ISO 8601.

## [Unreleased]

### Added

- **Workspace creation and board** — the new-workspace dialog links an issue or pull request from the forge (`#42`, URL or `owner/repo#42`) to prefill branch, base and prompt, fetches the base ref on request, offers sparse-checkout presets, runs a per-repository setup script with a configurable timeout (`timeoutSeconds` per hook, `setupTimeoutSeconds` in `.lumen/repo.json`), streams setup output into the dialog with cancel, and accepts an ordered prompt queue that runs after creation. Per-repository settings (`defaultBase`, `setupScript`, `setupTimeoutSeconds`, `includeGlobs`, `sparsePresets`) persist in `.lumen/repo.json` with a content-hash trust grant in `repo-trust.json` and editable fields in **Settings → Repository**. A workspace board (`/worktree board`, list header grid button) lists every workspace with agent state, branch, PR and CI status, last activity and Open/Prompt/Sleep actions. Sleeping and archived workspaces are skipped by automations with `skipped_sleeping` / `skipped_archived` runs. `lumen worktree` gains `sleep`, `archive`, `settings`, `trust` and `--fetch`, `--sparse`, `--link`, repeatable `--prompt`, `--setup-script`, `--setup-timeout`, `--no-setup`.
- **Insights pages** — **Usage & cost** (`/stats`) aggregates the bounded per-turn `usage.jsonl` ledger and session totals by day, model and session with input/output/cached token counts, native bar charts, a 7/30/90-day/all range filter and CSV export; **Session history** (`/history`) searches every session across workspaces with workspace, model, date and error filters, per-row open/fork/export/delete and bulk select/export/delete with confirmation; **Artifacts** (`/artifacts`) collects files the agent created or edited from tool events with a bounded preview, copy path/content and reveal in the inspector; **Skills & commands** (`/skills`) lists `.claude`, `.agents` and `.lumen` skills and commands from the user home and workspace with descriptions, persisted enable/disable state (honoured by the system prompt index and custom-command router), open file and template creation.
- **Account profiles** — named OpenGateway profiles (API key sets, base URLs, default models and model lists) stored only in the private provider config JSON (`LUMEN_PROVIDER_CONFIG`, or `<data dir>/provider.json`), with a profile switcher in **Settings → Chat & agent** and the model picker header, `/account [name]`, config mirroring plus provider rediscovery on switch, and a rate-limit/quota line derived from the provider's failure text in recent sessions.
- **Direct API providers** — `anthropic` Messages API and `gemini` generateContent adapters with streaming SSE, tool/function-call loops sharing the built-in tools, inline images, Anthropic prompt caching (`cache_control` on the system prompt, tools and last user turn) and extended thinking budgets with signature-preserving tool turns; keys read from `ANTHROPIC_API_KEY`/`ANTHROPIC_API_KEYS`, `GEMINI_API_KEY`/`GEMINI_API_KEYS`, `LUMEN_PROVIDER_CONFIG` sections and `~/.omp/agent/.env`.
- **Image attachments** — dropping or pasting an image path stages a base64 vision attachment (PNG, JPEG, GIF, WebP; 4 MiB and 4 images per message) with composer chips and image-only turns; OpenAI-compatible, Anthropic and Gemini requests send vision content blocks.
- **Web fetch and todo tools** — `web_fetch` with a strict SSRF policy (http/https only, no credentials, private/loopback/link-local/multicast addresses refused after DNS resolution including numeric host aliases, re-validated redirects capped at 5, 15 s budget, 2 MiB body and 40,000-character caps, content-type filter, HTML readable-text extraction); `todo` writes `.lumen/todos.json` and the chat shows a plan panel above the composer.
- **Editor buffers and navigation** — multiple open editor buffers with a tab strip (title, unsaved dot, close button, middle-click close, drag reorder, recent-buffer list, reopen closed buffer), a side-by-side split editor with independent scroll and same or different buffers, multi-cursor editing (`Cmd+D` next occurrence, `Cmd+Alt+Up/Down` add caret, `Alt+click`, edits at every caret with single-step undo), a path-and-symbol breadcrumb trail, Go to Symbol in File (`Cmd+Shift+O`, language-server outline while editing or a language-aware scan fallback), JSON/CSV/TSV table views with a raw/table toggle, image header metadata (dimensions and encoding detail) for JPEG, GIF and WebP, and session restore of open buffers, scroll offsets and caret positions.
- **MCP resources and prompts** — capability-negotiated `resources/list`, `resources/read`, `prompts/list` and `prompts/get` over stdio and Streamable HTTP with bounded results, exposed as `/mcp-prompts`, `/mcp-resources`, `/mcp-read` and `/mcp:<server>:<prompt>` slash commands.
- **Diff-based edits, diff approvals and file rollback** — `apply_patch` and `edit` built-ins accept unified diffs and search/replace blocks with fuzzy context matching, atomic multi-file apply, path/symlink checks and fixable failure messages; approval cards render the real inline/split diff with per-file and per-hunk approve/deny; per-turn content-addressed file checkpoints in `<data dir>/checkpoints/` list changed files under each assistant message and restore created, modified or deleted files to a chosen turn after confirmation via **Restore files** or `/rewind files [n]` + `/rewind confirm`; `PolicyEngine::evaluate_patch` evaluates multi-file patch paths.
- **Agent context management** — model-table context windows with an output reserve and per-family token estimates; automatic compaction of the oldest turns with the active model into a pinned summary message plus model-backed `/compact [focus]` (local fallback); bounded tool-call/result replay across turns; project memory files (`LUMEN.md`, `AGENTS.md`, `CLAUDE.md`) from the repository root through the workspace; cached-token parsing and per-model pricing fallback; a composer footer `tokens used / window` indicator and Context panel (`/context`).
- **Live browser panel** — the browser pane streams the workspace Chrome page over CDP (`Page.startScreencast` in PNG with `screencastFrameAck`, one pending frame plus one decoded frame, dropped-frame accounting and an 8 MiB cap), forwards mouse move/click/wheel, keys, chords and IME composition/text, resizes the page with the pane, tracks the CSS cursor shape, shows loading progress, live title and a favicon letter tile, live console/network logs, downloads notices, and reconnects with bounded backoff (relaunching a dead DevTools port); the find bar, emulation, clear data and tab switching run on the live connection.
- **Notifications and inbox** — in-app toast cards for agent finished, turn complete, approval needed, error and background job done, with Open, Approve and dismiss actions, same-session grouping, 8-second auto-dismiss for info cards and sticky approval/error cards; native banners off the UI thread only while Lumen is unfocused (`osascript`, `notify-send`, PowerShell toast) with per-event toggles, per-event sounds, do-not-disturb, local-time quiet hours and per-workspace mute; inbox filters (All, Unread, Turns, Agents, Approvals, Jobs, Errors), Clear read, open-source-session action and `/inbox filter`; `/notify dnd|quiet|mute [path]`; delivery test button and an OS capability/permission status card. Dock/taskbar badges are skipped with a stated reason (no AppKit `dockTile` / shell overlay binding).
- **Localisation** — a dependency-free string catalog in `lumen-state::i18n` with stable message ids, English source text, Korean translations, plural and argument formatting, and locale-aware numbers, dates and relative times; **Settings → General → Language** offers System, English and Korean, persists in `preferences.json` and applies live across the shell, sidebar, tabs, status bar, Settings, chat chrome and empty states, picker and command palette titles, onboarding, dialogs, source control, workspace lists and state status and error messages. Catalog and view-lint tests reject missing translations, argument mismatches, unknown ids and new raw user-facing literals.
- **Open paths and URLs** — `lumen <path>` opens a folder as a workspace or a file in its nearest workspace root; `lumen lumen://open?path=...&line=N` opens a file at a line (percent-decoded, `~` and `file://` accepted). The desktop app holds an OS lock on `desktop.lock`; later launches forward targets to the running window through `cli-queue.json` and exit.
- **In-window menu bar** — native-drawn File, Edit, View, Go, Window and Help menus with shortcuts from the keymap table, Open Recent workspaces/files from the persisted lists, and an About dialog (Help → About Lumen). Shown by default; toggle in **Settings → General → Menu bar** (`preferences.json` `menu_bar`).
- **Packaging associations** — macOS `Info.plist` `CFBundleDocumentTypes` and `CFBundleURLTypes` (`lumen` scheme); Linux desktop entry `Exec=lumen %F` and `MimeType` for folders, text, Markdown, JSON and the `lumen` scheme; Windows registry and protocol notes in the packaging guide.
- **Terminal depth** — split panes keep independent terminal sessions and tab lists with per-pane restore and close semantics; OSC 133 shell integration marks are parsed from the stream (no startup-file edits) for `Cmd+Up`/`Cmd+Down` prompt navigation, per-command exit status badges and **Copy last command output**; six named color schemes (Midnight, Paper, Tundra, Ember, Slate, Orchid) select in **Settings → Terminal**; the scrollback preference sizes the terminal history and the font size drives the grid metrics; printed `path:line` references open the viewer at that line.
- **Settings completion** — custom colour themes as JSON files in `<data dir>/themes/` with live reload, a **Colour theme** picker in Appearance, and terminal colour-scheme import (**Import colour scheme** in Terminal) from iTerm2 `.itermcolors`, Alacritty TOML/YAML, Ghostty and Kitty configuration files via in-tree parsers; imported schemes drive both the terminal ANSI palette and derived UI tokens. Editor font size now drives editor click and caret hit metrics. Notification sounds play on the real turn and agent completion path with per-event sound choices. **Reduce motion** follows macOS Reduce Motion off the UI thread (or forces Reduced/Full), stopping caret blink, pet animation and spring transitions. **Density** compact applies to sidebar, agent, activity, file-tree, context-menu and Settings rows. Terminal palette selection is wired into running sessions and OSC colour replies.

## [0.1.0] - 2026-12-19

First public release of the Lumen coding-agent workspace and its native UI framework.

### Added

- **Workspace shell** — macOS borderless rounded window with custom window controls; 36px header, 40px app rail, resizable sidebar and inspector, 23px status bar; light and dark themes; 93 named headless scenes.
- **Chat and agents** — streaming transcripts, markdown with headings, lists, quotes, tables, code blocks and italic; thought and tool timeline; tool approvals with per-cause error wording; retry; session fork, compaction, tree, rewind and export; parallel subagents; inbox, notifications, hooks and crash records.
- **Providers** — OpenGateway OpenAI-compatible SSE with key and base rotation and fallback models; Lumen Native tool harness; Codex CLI and Claude CLI adapters; Ollama local discovery. Usage and cost tracking per session.
- **Built-in tools** — workspace listing, reading, hashing, write and replace with `expected_hash`, bounded search, ranged reads, glob and task tools; Plan, Build, and Full modes; approval policies `ask`, `auto`, `deny`.
- **Editor** — file viewer with virtualized rows, syntax highlighting, markdown preview, binary hex view, find, copy, image and PNG preview; in-place edit mode with conflict detection, format-on-save, indent folding and auto-close pairs; Vim engine with marks, registers, ranges, substitution, folds, `:s`, `:r`, `:w`, tag objects, search patterns and visual selections, validated against a 5,533-case Vim 9.1 corpus.
- **Language servers and debugger** — stdio LSP client with diagnostics, hover, completion, references, rename (multi-file), code actions, signature help, outline, workspace symbols, problems panel, inlay hints, semantic tokens and a 25-entry server table; DAP client with launch configurations, attach, conditional/function/exception breakpoints, watch, threads, call stack, variables, inline values, compounds, `runInTerminal`, preLaunchTask and `/debug`; lldb-dap and debugpy verified.
- **Terminal** — PTY-backed tabs with reflow, truecolor, SGR, alternate screen, scrollback (configurable), search with case and regex toggles, selection, URL and OSC 8 links, context menu, file drop, exit and restart banner, and snapshot restore.
- **Workspace features** — lazy file tree with multi-select and undo; workspace search and replace; Quick Open and Jump palettes; git status, diff, stage, commit, amend, push, pull, sync, PR, blame, conflict resolution and AI commit message; worktrees with `.worktreeinclude`; GitHub and GitLab forge panels with checks and PR pages; Linear and Jira queries; browser panel over Chrome DevTools Protocol with screenshots, history, design annotations, emulation and logs; notes; local automations with schedules and run history; multi-repository projects; plugins with manifest trust; keep-awake.
- **Keymap and settings** — central 56-action keymap with per-platform defaults, conflict detection, `keybindings.json`, recording in the Shortcuts pane, `/keys` and palette labels; 17 settings panes with search; English and Korean UI; UI zoom, font sizes, word wrap, density and notification sound.
- **Mobile and remote** — companion PWA over loopback HTTP with one-time pairing, QR code, device list and revoke, transcript and approvals, range requests and SSE with resume, TLS proxy support and secure cookies; `lumen serve` daemon with single-instance lock; `lumen remote` SSH server with Ed25519 host key, password or `authorized_keys`, bounded REPL, and PTY size support.
- **CLI** — `status`, `sessions`, `ask`, `session send`, `file open`, `worktree list|create|remove`, `remote`, `companion`, `serve`, `completions`, `help`, with one command table driving help, completions and parsing.
- **UI framework** — `lumen-ui` retained keyed tree, flex/absolute/anchor/percent/min-max/aspect layout, closed-form springs, horizontal and vertical scrolling with thumbs, rounded clips, wrapped and ellipsized text, text input field, menus, focus management, live regions; `lumen-render` single instanced SDF pass, two-pass glass backdrop, cosmic-text/glyphon text, glyph atlas, tiny-skia SVG icons, PNG and image display, headless offscreen readback, shaped rounded transparent window; `lumen-framework` winit host, chords and raw chords, pointer modifiers and click counts, drag and drop, IME with macOS first-key Hangul repair, AccessKit hierarchy with incremental updates, headings, announcements and focus requests; headless `--snap`, `--tree`, `--script`, `--a11y`, `--scene`.
- **Agent platform** — `lumen-agent-core`, `lumen-agent-policy` default-deny engine with path and URL scope checks and secret redaction, `lumen-agent-runtime` with deterministic scripted harness, sandbox scope validation, approvals, cost ledger, trace and emergency stop; `lumen-agent-console` native console app.
- **Tooling and docs** — split workspace crates; `cargo-nextest` profiles and test groups; golden view and store tests; layout oracle; soak and leak tests; fuzz-style boundary tests; 17-scene pixel regression gate; allocation probe; opt-in real-tool suite; `scripts/check.sh`; CI for fmt, clippy, tests, docs, machete, deny, nightly flake hunt and opt-in pixel and real-tool runs; macOS `.app`/DMG and Linux AppDir/AppImage packaging scripts.

### Changed

- Default tool approval is `ask`; earlier stores migrate.
- Session store schema version 4 with delta recovery log, per-session serialization cache, atomic writes under a cooperative lock, streaming parse above 8 MiB, and multi-process merge.
- Long idle sessions with 2,000+ messages spill to cold transcripts under `<data dir>/transcripts/<pid>/`.
- `lumen-state` exposes no public fields on `State`; the view uses borrowed read views and intent methods.
- Status messages are typed; run, tool, and automation statuses use typed values with legacy JSON compatibility.
- UI interactions move to real elapsed time; caret blink is paint-only.
- Trackpad, wheel, pointer, and resize handling coalesce redraws and idle polling.
- Text measurement is shared through one process-wide cache across layout, hit testing, rendering, and accessibility.
- Workspace hooks and MCP servers require content-hash trust; plugins trust the manifest and directory hash.
- Credentials never print in `Debug`; remote host key, password, and `authorized_keys` are 0600 from creation.
- Settings that do not fit the store schema live in `preferences.json`.
- The workspace directory is `.lumen`; the plugin manifest is `lumen-plugin.json`; environment variables use the `LUMEN_` prefix.
- Release profile uses thin LTO and one codegen unit; dev builds optimize dependencies.

### Fixed

- Pressed buttons and menu rows keep a pressed tint while the pointer is held, exposed by the UI runtime (`Runtime::pressed_key`), and the tint no longer requires hover; windows shorter than 640 px no longer clip vertically because the height floor is gone from layout and overlays; wrapped editor lines no longer produce duplicate `edit.gutter.*` accessibility keys; caret blink and springs honour reduced motion.
- Session fingerprint hashes the full content, not only the first 32 bytes.
- Picker backspace deletes by grapheme cluster.
- Companion device tokens use SHA-256 with constant-time comparison and legacy migration; companion responses add `nosniff`, CSP, frame denial, and clean 431 close; 500 bodies leak no paths.
- Companion pairing requires a JSON POST body, enforces a TTL, and burns the code after 10 failures per minute or 30 total.
- Companion request deadline, transcript and approval caps, and bounded channels prevent unbounded growth.
- Streamable HTTP MCP, MCP reader bounds, MCP status/trust/untrust commands, and bounded tool-JSON repair.
- Provider errors are typed; `Retry-After` is honored and clamped; invalid UTF-8 and overlong CLI lines do not end a stream; large command output drains instead of stalling the child.
- Remote SSH rejects empty passwords, writes private files 0600 from creation, fixes `authorized_keys` newline handling and duplicates, and honors PTY size and user.
- Egress allowlist blocks URL parser-disagreement bypasses; blocked paths compare case-insensitively.
- Sandbox refusal records `Denied` instead of stranding a run in `AwaitingApproval`.
- Terminal session kill works on macOS without `pkill -s`, kills descendants and process groups with a pid-reuse guard, errors on missing cwd, and protects `terminals.json` with 0600 and `.corrupt` copies.
- Exited terminal tabs no longer swallow app shortcuts; closing a busy tab asks twice; a freshly spawned shell no longer reads as busy.
- Explorer and file operations stay inside the workspace; delete keeps the active session when removing another; rename, move, and delete are undoable.
- Export defaults to `<data dir>/exports/`; file menu actions follow state; context menus support keyboard navigation and focus restore.
- Tab drag moves the tab, not the window; exited terminals release shortcuts; pickers select the current value on open.
- Transcript drag selection, double-click word, triple-click paragraph, and Cmd+C copy selection first.
- Quitting mid-turn persists the partial answer as interrupted and repairs empty replies on load.
- Error rows show the latest real failure without stale auth errors masking later failures.
- LSP requests during `initialize` are answered; edit application is no longer quadratic; transient `-32801` is not shown as an error; rust-analyzer indexing status waits for a real answer.
- Dark glyph colors render with requested values on non-sRGB targets; rounded clips, hover overlays, and hit tests follow per-corner radii.
- Oversized snapshots return `RenderError::InvalidSize` instead of aborting wgpu; readback row alignment is overflow-checked; lost surface escalates to device rebuild.
- Deep element trees lay out and drop iteratively with a depth cap; NaN and negative styles do not create non-finite hit targets.
- Undo history is bounded by bytes; editor typing is incremental; viewer rows and markdown preview virtualize; transcript height estimates are accurate enough to remove scroll jumps.
- Save debounce and external session polling use an injectable clock; background commands are capped at 16; refused commands report without running.
- Git, forge, browser, project, LSP start, DAP stop, terminal restore, extension discovery, `/export`, and draft autosave run off the UI thread.
- Workspace search and replace, git conflict resolution, note creation, screenshots, and exports use atomic writes.
- TZif overflow, UTF-16/BOM handling, 700px-width clipping, keyboard traps in dialogs, settings Tab typing, and light-theme contrast issues.
- Vim `:w <file>`, `H`/`M`/`L` on wrapped rows, tag objects, `:s`, ranges, folds, registers, and marks match the recorded corpus.
- Soak, leak, and boundary fixes: PTY writer, file job workers, caches, launcher zombies, LSP/DAP queues, provider drains, hooks, scroll, undo, and shape caches.

### Security

- Workspace hooks, workspace MCP servers, and plugins are gated by content-hash trust stored in `workspace-trust.json` or `plugin-state.json` (0600, locked, atomic).
- Approval defaults to `ask`; `lumen ask` defaults to deny.
- Path confinement for file commands, editor writes, exports, notes, and worktree includes.
- Atomic private writes for durable user data; data directory 0700; secrets 0600.
- Remote and gateway credentials mask in `Debug`; URL transport requires HTTPS except loopback; `LUMEN_ALLOW_INSECURE_HTTP` is explicit.
- Companion and daemon refuse non-loopback binds without `--insecure-http`; cookies require same-origin and carry `HttpOnly; SameSite=Strict; Path=/`, plus `Secure` behind TLS.
- Remote SSH REPL refuses `!cmd` and non-allowlisted slash commands; host key and password files require owner-only permissions.
- Local-only crash records; no telemetry.

### Performance

- Dirty frame on a 200-message session: 13 ms → 0.19 ms; 1,000 messages: 30 ms → 0.18 ms; measure cache misses 27,000 → 0.
- Cold chat first frame at 600 messages: 1,154 ms → 3.6 ms; height estimate error 31–57% → 0.7–2.0%.
- Save log bytes per 20 turns: 108 MB → 5.6 MB; 50k-message session resident memory: 59 MB → 139 B.
- 5k-line editor keystroke p50: 1.23 ms → 0.39 ms; 2 MB buffer keystroke: up to 43 ms → about 5.5 ms.
- Font scan and four weights: about 175 ms → about 43 ms; 17-scene gate wall time: about 30 s → 17 s.
- Accessibility signature and tree build at 20,000 hits: about 340 ms → about 3 ms.
- Provider stream pump latency: 6–7 ms → 0.05 ms; typed SSE parser: 114 ms → 55 ms per 100k chunks.
- Allocation reductions: `Arc<str>` keys, text pool, negative SVG cache, per-text font lock, resize coalescing, single-pass tree commit.
- Release binary 32.8 MB → 25.3 MB with thin LTO and one codegen unit.

### Removed

- Single-crate application layout; code now lives in focused workspace crates.
- Unbounded caches, queues, channels, history, and output reads.
- Ad-hoc string statuses, duplicated process helpers, duplicated function-status helpers, and hand-rolled LSP/DAP framing copies.
- Legacy vendor-specific design and planning notes.

