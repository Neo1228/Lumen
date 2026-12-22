# Architecture overview

Lumen separates three layers inside one process. At the bottom sits the reusable UI framework (`lumen-ui`, `lumen-render`, `lumen-framework`, `lumen-input`); in the middle sits application state (`lumen-state`) that composes the domain crates; at the top sit the view and execution hosts (`apps/lumen`, `lumen-cli`, `apps/agent-console`). The boundary between state and view is one-way.

## In one paragraph

Plain Rust state and `view(&State, &mut Cx<State>) -> El` produce a keyed element tree. Layout and springs turn it into a flat render scene; one instanced SDF draw and a glyph atlas paint it. The same runtime runs headlessly for PNG, tree, and scripted-input verification.

## Execution flow

```mermaid
flowchart LR
  IN["Input<br/>keys, pointer, wheel, IME, file drop"] --> HOST["lumen-framework<br/>window host / headless host"]
  HOST --> STATE["lumen-state<br/>state mutation"]
  STATE --> VIEW["apps/lumen/view<br/>build El tree"]
  VIEW --> RT["lumen-ui Runtime<br/>commit, layout, springs, hits"]
  RT --> SCENE["Scene<br/>Rect / Text / Icon / HitTarget"]
  SCENE --> REN["lumen-render<br/>wgpu, glyph atlas"]
  REN --> OUT["Window surface or offscreen PNG"]
  STATE --> BG["Worker threads<br/>files, git, LSP, DAP, provider, PTY"]
  BG -->|"JobSlot poll"| STATE
```

See [data-flow.md](data-flow.md) for the step-by-step flow.

## Application shell

`apps/lumen` is split into `main.rs` (CLI dispatch and `AppSpec` wiring), `view/` (screen composition), theme tokens, and icons. `lumen-state` does not expose fields to the view. The view reads borrowed views (`reads.rs`), single-fact getters, and intent methods; it never assigns state.

| Area | Layout |
| --- | --- |
| Top header | 36px. Tab strip, session and page tabs, window controls (custom title bar) |
| App rail | 40px. Sessions, Inbox, Terminal, Split terminal, Settings |
| Left sidebar | 280px default (220–500px). Sessions, search, agent status, recent tool activity |
| Center | One tab strip: chat (736px lane max), Terminal, Browser, editor buffers (source, Markdown preview, images), Diff, Settings, Inbox, Tasks, PR |
| Right inspector | 350px default. Lazy file tree, search, Source Control list, notes (and the viewer, editor and diff with the side-panel option) |
| Status bar | 23px. Model, mode, approval policy, usage, branch, host |
| Overlays | Command palette, Quick Open, Jump, context menus, approval cards, worker sheet, pet |

Geometry constants are shared between `crates/lumen-core/src/layout.rs` and the view's `metrics.rs` modules. `scripts/regression_gate.sh` compares every scene (344) at 2x as PNG or normalized tree hashes.

## State model

- `State` owns sessions, tab and dock layout, editor, terminal, browser, forge, LSP, DAP, agent runs, pending approvals, and settings.
- Persistence lives in `lumen-state/src/persist/`: schema, streaming reads, locked writes, delta log, cold transcripts.
- Slash commands are one table in `slash/table.rs` (88 entries, 107 names including aliases) that drives routing and `/help`.
- The keymap is one table in `keymap/table.rs` (137 actions) that drives dispatch, `/keys`, palette shortcut labels, and the Shortcuts settings page.
- Settings is a full-window view with 30 panes in five groups: General and Plugins (General, Plugins); Agents (Chat & agent, Bots, Voice, MCP servers, Share skills, Automations, Artifacts, Usage & sessions); Connections (Remote hosts, Orchestration, Mobile, Sharing, Integrations); Workspace (Workspaces & input, Editor, Terminal, Quick commands, Git, Repository, Task sources, Browser & computer use); App (Appearance, Notifications, Keyboard shortcuts, Privacy & security, Advanced, Experimental, About).

## Threading and jobs

The UI thread polls registered job slots in order from `State::tick`. File scans and reads, git, forge, browser, LSP, DAP, formatters, provider streams, PTY I/O, and automations run on worker threads and return results to the UI thread. A source-scanning test fails when a job slot is left unregistered. See [threading.md](threading.md).

## Persistence

| Item | Location and format |
| --- | --- |
| Session store | `<data dir>/sessions.json` (schema version 4), atomic replace on compaction |
| Session journal | `<data dir>/sessions.log.jsonl` (header, recovery checkpoint and incremental delta lines; compacts after 4 MiB) |
| Store lock | `<data dir>/sessions.lock` (cooperative advisory lock) |
| Composer draft | `<data dir>/draft.json` (650ms idle autosave, 1 MiB cap) |
| Preferences | `<data dir>/preferences.json` (language, notifications, font sizes, wrap, scrollback) |
| Cold transcripts | `<data dir>/transcripts/<pid>/` (sessions over 2,000 messages idle for 120s) |
| Workspace trust | `<data dir>/workspace-trust.json` (0600, bound to content SHA-256) |
| Keymap, MCP, automations, projects | `keybindings.json`, `mcp.json`, `automations.json`, `projects.json`, `plugin-state.json` |

See [persistence.md](persistence.md) for the full file list and rules.

## Security summary

- Default approval policy is `ask`. File writes and shell execution require per-call approval.
- Repository `.lumen/hooks.json`, `.lumen/mcp.json`, and plugins run only after an explicit grant bound to the canonical workspace path and content SHA-256.
- Durable files use the atomic and private-write (0600) paths in `lumen_core::fsutil`.
- The companion server and `lumen serve` bind to `127.0.0.1` by default and use a one-time pairing code, hashed device tokens, same-origin checks, and `HttpOnly` + `SameSite=Strict` cookies.
- The remote SSH server uses an Ed25519 host key, 0600 secret files, and a bounded REPL allowlist.

See [security.md](security.md) for details.

## Accessibility and input

- AccessKit trees are built from keyed elements and expose hierarchy, roles, labels, values, checked and expanded state, focus, actions, and live regions. Node IDs derive from keys and stay stable across frames.
- Apps request focus with `FocusTarget::{Key, TreeId, Clear}`; opening an overlay saves focus and closing restores the invoker.
- IME is gated by `wants_ime` and `ime_cursor_area` and uses the `ImeEvent` preedit/commit path. The macOS first-key Hangul repair lives in `window/first_key.rs`.
- One process-wide `TextMeasureCache` is shared by layout, hit testing, and rendering.

See [accessibility-ime.md](accessibility-ime.md) for details.

## Platforms and quality

macOS is the verified interactive shipping target. CI lints and tests Linux with workspace clippy, nextest and doctests, launches the Linux build, compile-checks Windows, and verifies release archives; interactive window, input, and GPU paths are not verified there. Tests comprise 2,683 `cargo-nextest` items, a 344-scene pixel gate, a 5,533-case Vim corpus, soak and leak tests, and an opt-in real-tool suite.

- [../development/testing.md](../development/testing.md)
- [../development/quality-gates.md](../development/quality-gates.md)
- [../development/platforms.md](../development/platforms.md)
- [../development/roadmap.md](../development/roadmap.md)
- [performance.md](performance.md)
