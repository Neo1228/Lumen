section: Added

- IPC push events: `events.subscribe`/`events.unsubscribe` deliver topic-filtered events on a control connection (latest snapshot replayed on subscribe); new handlers `settings.set`, `fs.watch`, `terminal.rename`, `window.close/minimize/maximize`, `app.relaunch`, `plugins.list`, and `lumen ipc watch [--topics] [--once]`.
- MCP stdio server now handles `notifications/cancelled`: a cancelled tool call replies `-32600 Request cancelled` before or after the backend call instead of returning its result.
- Native crash detection without in-process signal handlers: a session marker plus OS crash report (.ips/WER/core) capture stores a `source: "signal"` report with a bounded dump copy under `crashes/dumps/` when the previous run ended abnormally.
- Bounded structured file logging (`logs/lumen.log`, 2 MiB, 3 rotations) with `LUMEN_STARTUP_DIAGNOSTICS=1` `[startup]` milestone lines; update/daemon/panic lifecycle events are logged.
- Linux Unity `LauncherEntry` D-Bus badge updates wired to `app.set_badge`; new startup/idle CPU/memory/large-repo perf budget harness (`scripts/ci/perf_budget.py`) and `perf-budgets` CI job; `url_scheme::unregister` for Windows cleanup; `parse_os_open_targets` document filter.
