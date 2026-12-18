# Changelog

All notable changes to Lumen are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and dates use ISO 8601.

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

