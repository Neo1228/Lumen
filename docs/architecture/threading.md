# Threading and job model

## Principles

- The UI thread solely owns `State`, the runtime tree, and the scene. Other threads never touch `State`.
- Blocking work runs on worker threads and returns results over channels. The UI thread polls channels in `State::tick` and runs only continuations.
- Worker threads are per-job. Long-lived streams use dedicated threads and bounded channels.
- `panic = "abort"` is not set; worker jobs rely on unwinding.

## `JobSlot` registry

`JOBS` in `crates/lumen-state/src/tick/jobs/mod.rs` is the ordered list `State::tick` runs. Each slot declares:

| Field | Purpose |
| --- | --- |
| `name` | Stable identifier for diagnostics and the registration test |
| `covers_fields` | Source fields the slot owns |
| `covers_polls` | `poll_*` functions the slot drives |
| `pending` | `is_pending` function; true while work a poll notices finishing is in flight |
| `poll` | Advance once; returns whether something visible changed |
| `settle` | Whether `settle_background_jobs` waits for this slot |

Slots with `pending = None` are excluded from `has_pending_io`, `idle_poll_interval`, and `settle_background_jobs`. `settle = true` marks one-shot work (not long-lived streams or timers) that `settle_background_jobs(max)` waits for during scenes, scripts, and tests.

A registration test scans the source and fails when a worker field or `poll_*` function is missing from the registry. Add one slot when adding a job.

### Registered slots (39)

| Group | Slots |
| --- | --- |
| Saving | `workbench_save`, `save_worker`, `flush_save`, `autosave_draft` |
| Files and extensions | `file_jobs`, `hydrate_cold`, `evict_cold`, `editor_disk`, `extensions_load`, `notes_save` |
| Input and UI | `status_age`, `tooltip`, `approval_gate`, `settings_ui`, `nav`, `pet` |
| External queues | `external_queues` (CLI queue, companion approvals, external session merge) |
| Editor tools | `format_job`, `lsp_job`, `debug`, `dap` |
| Search | `quick_job`, `grep_job`, `search_panel` |
| Workspace | `automation_job`, `automations`, `workspace_info`, `scm`, `diff` |
| Terminal | `terminal_restore`, `terminal_session` |
| Agents | `turn_events`, `agents`, `agent_launch` |
| Other | `async_io`, `notes`, `tasks`, `hook_failures`, `keepawake` |

### State queries

| Method | Meaning |
| --- | --- |
| `State::tick()` | Poll every slot in order; return whether anything visible changed |
| `State::has_pending_io()` | Whether any slot with `pending` is in flight |
| `State::settle_background_jobs(max)` | Poll `settle` slots every 5 ms until done or `max` elapsed (never starts new work) |
| `State::wants_frames()` | True while a tooltip, image or scroll glide needs frames; a snapshot run also waits for turns and pending I/O |
| `State::idle_poll_interval()` | Sleep until the next idle tick |

## Idle polling and wakeups

A thread that queues something for the UI thread calls `lumen_core::jobs::notify_completion()` after the push: the PTY reader (local and daemon-held shells), chat turn and remote link threads, approval requests, the language server and debug adapter readers, the IPC server and the agent hook server. A new source must do the same, or it is seen only at the next poll.

The window host (`framework/src/window`) merges wakes until a frame starts. A wake within 8 ms of the last frame waits out the rest of that gap; a later one draws at once.

Intervals from `crates/lumen-state/src/host.rs`.

| State | Interval |
| --- | --- |
| Visible terminal with output in the last 500 ms | 40 ms (`TERMINAL_POLL`): exit reaping, synchronized-update and prediction timeouts, selection autoscroll |
| Visible terminal, quiet | 200 ms (`TERMINAL_IDLE_POLL`): the same, plus bell flash and screen snapshot |
| Work with no wake or a short timer (pending I/O, save request, recent hidden terminal output, tooltip, view jobs) | 180 ms (`IDLE_POLL`) |
| Running turn or agent | 250 ms (`ACTIVE_TURN_POLL`): elapsed seconds, stop grace, stall notice |
| Otherwise, editor open | 500 ms (file stamp recheck) |
| Otherwise, including an idle language server or debug adapter | External session poll period (`EXTERNAL_SESSION_POLL`); 2 s while the window is unfocused |
| Floor | 10 ms (`MIN_WAKE`) |

Caret blink and spinner steps are runtime timers independent of state polling. A running turn asks for no frames by itself; animations on screen do.

### Measuring

Use a release build, one window, on AC power.

- Idle wakeups (macOS): leave the window alone for 30 s in the state under test (idle chat; one LSP file open; a silent `sleep 300` tool call), then run `top -l 11 -s 1 -stats pid,idlew -pid <pid>`. `idlew` is cumulative: subtract the second sample from the last and divide by 9.
- Key to echo: run Typometer against a Lumen terminal running `cat` with predictive echo off, 200 characters with a 1500 ms delay (so each key follows silence) and again with 30 ms. Compare medians and maxima with the previous build.

## `spawn_task`: slow commands

`crates/lumen-state/src/tasks.rs`.

- A command handler validates input, spawns the blocking part with `spawn_task(label, work, done)`, and returns.
- Concurrent task cap: `MAX_TASKS = 16`. Beyond that, the status reads "Too many background commands running; not started: <label>" and the command does not run.
- While running, the status line reads `Working… <label>`.
- Each task stores the issuing session ID and workspace path in `TaskOrigin`. Its continuation runs with the issuing session active, then restores the user's current session.
- Workspace-dependent continuations check `task_workspace_is_current()` or use `task_workspace()`. View-only effects are gated by `task_in_foreground()`.
- Targets: `/run`, `/git*`, forge, browser, project status, git diff viewer, hooks, skills install / update / update check / import preview, and SSH remote actions (connect, reconnect, tree, workspace open, prompt). Commands that once blocked the UI for 15–30 s return in tens of microseconds.

- SSH remote actions: the worker owns the stdio transport while an action runs (`RemoteSession::busy`); an action that arrives meanwhile is dropped, Disconnect abandons it. Each action has one overall deadline and reconnects at most once, not once per directory.
- `scripts/ci/ui_thread_guard.sh` fails when a `crates/lumen-state` file gains a blocking call.

## Job utilities

`crates/lumen-core/src/jobs.rs`.

- `Job<T>`: runs a closure on a thread and receives the result over `mpsc::Receiver<T>`. `poll()` returns `Pending`, `Done(T)`, or `Lost` (worker panicked).
- Dropping a `Job` detaches the worker. The worker still finishes and its result is discarded. Values moved into the closure (such as a language server child process) drop on the worker thread, so cancel and quit never wait for them.
- `join_within(handle, limit)`: join if the thread ends within `limit`; otherwise detach. Prevents a grandchild holding a pipe from blocking the UI.

## Processes and terminals

- Process helpers live in `lumen-common::proc` (re-exported as `lumen_core::proc`): `read_bounded`, `spawn_group`, `wait_bounded`, `capture`, `capture_until`, `kill_tree`, `kill_process_tree`, `kill_groups`, `read_capped`.
- Commands whose output exceeds the cap still drain the excess to avoid SIGPIPE or blocking.
- On Unix, process groups and a `ps` snapshot kill descendants with a pid-reuse guard. Windows uses `taskkill /T /F` (runtime unverified).
- A PTY session owns `portable-pty` and its own event loop. It leaves a snapshot when closing. In-process sessions end with the app; on macOS and Linux, shells held by the background terminal daemon keep running and the next launch joins them again (see [Terminal](../guide/terminal.md)). The daemon holds the agents of ACP chat turns the same way, as pipe sessions with a sequenced log and one client at a time; the provider thread is the client, and it replays the log when it joins (see [Turns that outlive the app](../guide/agent-chat.md#turns-that-outlive-the-app)).
- Restore jobs such as `terminal_restore` run off the UI thread.

## Stream and queue bounds

| Stream or queue | Bound |
| --- | --- |
| Provider turn event channel | 512 |
| Remote SSH output queue | 256 chunks |
| Remote SSH input queue | 1024 |
| MCP reader queue | 64 |
| CLI child stdout line | 4 MiB cap; invalid UTF-8 kept lossily |
| Companion approvals and transcripts | Bounded |
| `JobSlot external_queues` | Poll of CLI queue files, companion approvals, external session stamps |

## Write threads

- Session save: desktop debounces for 400 ms, then the `save_worker` slot tries the lock. If unavailable it retries for up to 5 s (`STORE_LOCK_TIMEOUT`). The writer thread (`persist/writer.rs`) performs the write.
- Draft save: 650 ms after editing stops, a worker writes `draft.json`.
- Cold transcript spill: cached session JSON is written to `transcripts/<pid>/`.
- File operations (create, rename, delete, undelete, duplicate, plugin trust/enable/reload), extension discovery, and `/export` run on workers.

## Shutdown and contention

- Normal exit (`Drop`) flushes pending session saves.
- SIGINT, SIGTERM and SIGHUP set a flag that the tick and server loops poll, so they exit normally and flush. A second signal ends the process at once and can lose the last change in the 400 ms desktop debounce window; atomic replace keeps the store consistent.
- `lumen serve` holds one advisory lock on `<data dir>/serve.lock` for its lifetime; a second daemon exits with a clear error.
- The desktop app allows multiple processes. Concurrent writers take `sessions.lock` and merge sessions on save, so they do not overwrite each other's turns.
