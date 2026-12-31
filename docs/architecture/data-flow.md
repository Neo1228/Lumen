# Data flow

## Input → state → view → scene → render

```mermaid
sequenceDiagram
  participant OS as OS / winit
  participant FW as lumen-framework
  participant ST as lumen-state
  participant VIEW as apps/lumen/view
  participant UI as lumen-ui Runtime
  participant REN as lumen-render
  participant SURF as Window surface / PNG

  OS->>FW: keys, pointer, wheel, IME, resize, file drop
  FW->>ST: AppSpec callbacks (on_key, on_chord, on_pointer_*, on_scroll, on_file_drop)
  ST->>ST: intent handling (state change, save() request, spawn_task())
  FW->>ST: on_tick → State::tick()
  ST-->>FW: dirty flag, idle_poll_interval, wants_frames
  FW->>UI: commit(view) → El tree
  VIEW->>ST: read views, getters, intent methods
  VIEW-->>UI: El
  UI->>UI: layout, spring integration, hit targets, Scene
  UI-->>REN: Scene
  REN->>SURF: instanced SDF + glyph atlas (or offscreen readback)
```

### 1. Window host

`AppSpec` carries the title, logical size, state factory, view, scene list, and optional callbacks. `lumen-framework::run` parses arguments and starts either headless mode (`--snap`, `--tree`, `--script`, `--scene`, `--size`, `--scale`, `--at`, `--a11y`) or a native window.

- Keyboard: `AppSpec::on_chord` gets the first chance and returns consumed; otherwise the event goes through `KeyInput`. While `wants_text_input` is true, Space, Enter, and Escape go to text input and never activate a focused button.
- Pointer: `on_pointer_down`/`on_pointer_down_ext` (modifiers, click count), `on_pointer_up`, `on_pointer_move_changed`, `on_hover`, and `on_context` map to state methods.
- Wheel and scroll: `on_scroll`/`on_scroll_at` find the scroll container at the pointer and move it.
- Text input and IME: `wants_ime`, `ime_cursor_area`, `wants_text_input`, `wants_raw_tab`, `wants_raw_ctrl`, and `wants_raw_escape` gate host behavior.
- Window: `custom_titlebar`, `window_radius`, `window_outline`, `ui_zoom`, `theme_dark` control the macOS borderless rounded window and zoom.
- Tick: `on_tick(State::tick)` polls registered job slots; `busy`/`idle_poll` decide whether to keep drawing and how long to sleep.

### 2. State mutation

`State` owns all application state. Intent methods produce three side effects.

- Persistence request: `save()` records a debounce timestamp (400 ms on desktop). The `save_worker` slot on `tick` performs the write, and `Drop` flushes the last request.
- Job spawn: `spawn_task` validates, runs the blocking part on a worker thread, and caps concurrent tasks at 16.
- Status message: in-flight commands show `Working… <label>`; a one-off status returns to `Ready` after 8 seconds.

### 3. View assembly

The view (`apps/lumen/src/view/`) reads `State` and returns an `El` tree. Layout constants and pointer-to-caret geometry are shared between `lumen-core::layout` and the view's `metrics.rs` modules. The chat transcript and large file viewer build only visible rows.

- Chat: per-message height model (`view/chat/estimate.rs`). Exact measurement up to 48 messages; long sessions use estimates anchored to the scroll position.
- Viewer: cached row index (`extents.rs`) builds only visible rows. Reads are capped at 8 MiB.
- Markdown: per-message cache with a byte cap.
- Pickers: Quick Open ranking, Jump, command palette. Context-menu and picker keyboard navigation share `menu_nav`.

### 4. Runtime and scene

`lumen-ui::Runtime` owns plain state, the view function, logical viewport, theme, retained tree, scene, clock, motion tracks, and pressed target.

- `commit`: reruns the view only when state or layout is dirty. Collects keyed absolute and motion targets and retargets springs without resetting velocity.
- `frame(dt)`: advances the clock by real elapsed time (springs step at most 0.05 s), then rebuilds layout, hits, and scene from the retained tree without rerunning the view.
- Caret blink is paint-only (`El::blink`, `Scene::blinkers`) and does not rebuild the view.
- Hit targets are emitted in paint order and the topmost wins. Hit testing honors rounded clips and scroll offsets.
- `Scene::render_hash` lets the window host skip rendering when painted content did not change, unless a frame is forced.

### 5. Render

`lumen-render::Renderer` renders backdrop layers into an offscreen texture, blurs them with a 9-tap pass, then draws normal rectangles as 24-float instances (geometry, clip, per-corner radii) in one instanced SDF draw. Text is shaped by cosmic-text/glyphon and cached in a glyph atlas.

- Glyph colors are sRGB bytes: `ColorMode::Web` on non-sRGB targets, `ColorMode::Accurate` on sRGB targets.
- Rounded clips multiply coverage by a second SDF in the fragment shader; text is split into pixel-row bands that follow the arc.
- Headless rendering uses the same pipeline into an offscreen texture and reads back 256-byte aligned rows to write PNG.
- The window uses `CompositeAlphaMode::PreMultiplied` with a shape pass to cut rounded corners and draw a 1 logical px outline.

## Chat turns

```mermaid
sequenceDiagram
  participant U as User
  participant ST as State
  participant PR as lumen-provider
  participant NET as OpenGateway / CLI / local
  participant TOOL as Tools and approval
  participant PS as persist

  U->>ST: Enter / Cmd+Enter
  ST->>PS: save() debounce request
  ST->>PR: streaming request (worker thread)
  PR->>NET: SSE / JSONL / HTTP
  NET-->>PR: text deltas, tool calls, usage
  PR-->>ST: ChatEvent channel (512 per turn)
  ST->>ST: turn_events slot applies on tick
  alt tool call
    ST->>TOOL: policy evaluation → approval card when Ask
    TOOL-->>ST: approve, deny, or auto-run result
    ST->>PR: result passed into the next turn context
  end
  ST->>PS: save() and log delta on turn completion
  ST->>ST: inbox, notification, hook events
```

- The model context keeps the latest 24 messages; older messages are dropped with a truncation marker.
- Provider streams use typed `ProviderError` (status, `Retry-After`, transport, parse). A 429 waits `max(backoff, Retry-After)` capped at 30 s.
- Each model request gets 4 attempts on 429, 5xx, transport errors and cut streams; tools that ran are not run again. When text was already shown, the model is asked to go on from it. The gateway's first request is retried by its key and base rotation instead.
- A stream that ends with no terminal marker (`[DONE]`, finish reason, `message_stop`) is an error. A length stop gets one continue round, then a notice; a safety stop is shown. Calls of a cut answer are not run.
- Requests are read on their own thread, so Stop returns while the server is silent.
- Codex and Claude CLI providers are discovered on `PATH`. Ollama discovers the local API.
- On failure the last good key is tried first, and error wording follows the cause: usage limit, rate limit, sign-in, busy, or a quoted failure.

## Tool calls and approval

```mermaid
flowchart TD
  A["Agent tool call"] --> B["Policy evaluation (mode, rules)"]
  B -->|Deny| C["Record denial, no side effect"]
  B -->|Ask| D["Create PendingApproval"]
  D --> E{"User decision"}
  E -->|Approve| F["Path and command validation"]
  E -->|Deny| C
  F -->|Out of scope| C
  F -->|Pass| G["Run on worker"]
  G --> H["Record result and status"]
  B -->|Allow| F
```

- Modes: `Plan` (read and search only), `Build` (workspace tools), `Full` (unrestricted).
- Approval policy: `/approvals auto|ask|deny`. Default `ask`.
- `write_file` and `replace_in_file` support an `expected_hash` optimistic concurrency check.
- Shell commands run with a scrubbed environment, workspace cwd, 120 s default timeout (600 s maximum), and output and read caps. `.git` writes are blocked outside `Full`.
- `lumen ask` runs non-interactively with `--approvals deny` by default.

## Background jobs

```mermaid
flowchart TD
  CMD["Command handler"] --> VAL["Validate input"]
  VAL --> SPAWN["spawn_task<br/>max 16"]
  SPAWN --> W["Worker thread<br/>git, files, forge, browser, LSP, DAP"]
  W --> CH["mpsc result channel"]
  CH --> SLOT["tick job slot"]
  SLOT --> CONT["UI-thread continuation"]
  CONT --> ORIG["Report to issuing session and workspace"]
```

A task remembers the session and workspace that issued it. Its continuation runs with that session active and restores the user's current session afterward. Workspace-dependent continuations check `task_workspace_is_current()` or use `task_workspace()`.

## Headless path

- `--snap PATH`: render the same runtime to an offscreen texture and write PNG.
- `--tree PATH`: print or write the element tree, layout rects, keys, roles, labels, and handlers.
- `--script FILE.json`: replay `click`, `wait`, `frames`, and `snap` on a virtual clock.
- `--a11y`: print the deterministic accessibility tree.
- `--scene`: apply a named state builder from `lumen-state/src/scenes.rs`. `scripts/regression_gate.sh` renders every scene in that table.

The same `Runtime` drives the window and headless runs, so tests exercise real layout, hit testing, handlers, and springs.
