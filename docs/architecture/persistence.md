# Persistence

## Data directory and path rules

Precedence: `LUMEN_HOME`, `$XDG_DATA_HOME/lumen/lumen`, macOS `~/.lumen`, Windows `%APPDATA%\lumen\lumen`, otherwise `~/.local/share/lumen/lumen` (`lumen_provider::lumen_data_dir`). A directory left by an earlier release is used in place when the current one does not exist (see [Environment variables](../reference/environment.md)). The data directory is created and tightened to `0700`.

| Purpose | Location |
| --- | --- |
| Model catalog | `LUMEN_MODELS_FILE`, `$XDG_CONFIG_HOME/lumen/models.yml`, `~/.config/lumen/models.yml`, `~/.omp/agent/models.yml` |
| Provider config | `LUMEN_PROVIDER_CONFIG` JSON |
| MCP config | Workspace `.lumen/mcp.json`, `mcp.json` (after trust), `<data dir>/mcp.json` |
| Font scan cache | `LUMEN_FONT_CACHE_DIR`, macOS `~/Library/Caches/lumen`, Windows `%LOCALAPPDATA%\lumen`, Linux `$XDG_CACHE_HOME/lumen` |
| Trash | macOS `~/.Trash`, Linux `$XDG_DATA_HOME/Trash` with `.trashinfo` records |
| Workspace-local | `.lumen/` (hooks, MCP, plugins, notes, launch and tasks, workspace checkpoints) |

## Store files

| File | Location | Contents and format |
| --- | --- | --- |
| `sessions.json` | Data directory | Full snapshot: sessions, active index, provider/model/effort/mode, tabs and dock layout, scroll and sidebar widths, approval policy, inbox and checkpoints. Schema version 4 |
| `sessions.log.jsonl` | Data directory | Incremental journal: header naming the snapshot digest, one recovery checkpoint, then per-save delta lines |
| `sessions.log.jsonl.1` | Data directory | Previous journal kept during compaction for recovery |
| `sessions.lock` | Data directory | Cooperative advisory lock for the session store |
| `draft.json` | Data directory | Unsent composer draft and cursor: `{"draft":"…","cursor":N}`, max 1 MiB |
| `preferences.json` | Data directory | Language (en/ko), turn and agent notifications, sound, indent width, terminal shell, scrollback, copy-on-select, density, editor and terminal font sizes, word wrap |
| `transcripts/<pid>/` | Data directory | Cold session spill files. Folders of other processes older than 24 h are removed |
| `workspace-trust.json` | Data directory | Workspace hook and MCP trust grants (0600, locked, atomic) |
| `mcp-tools.json` | Data directory | Approved MCP tool definitions, token cost and last call per server (0600, locked, atomic) |
| `folder-review.json` | Data directory | Hashes of the files shown on the folder review screen, used to mark changes (0600) |
| `repo-trust.json` | Data directory | Per-repository settings trust grants (canonical repository root and SHA-256 of `.lumen/repo.json`) |
| `keybindings.json` | Data directory | `{ "bindings": { "<action id>": ["Mod+Shift+T"] } }` |
| `mcp.json` | Data directory or workspace | MCP server definitions (`mcpServers`) |
| `automations.json`, `automations.runs.jsonl`, `automations.cursor.json`, `automations.leases/` | Data directory | Scheduled automations, run history, cursor and leases |
| `projects.json` | Data directory | Multi-repository projects |
| `agent_catalog.json` | Data directory | Agent catalog |
| `plugin-state.json`, `plugin-state.lock` | Data directory | Plugin trust and enable state |
| `companion-state.json` | Data directory | Snapshot polled by the companion PWA and remote clients |
| `serve.lock` | Data directory | Single-daemon lock for `lumen serve` |
| `windows.json`, `windows.lock`, `window-locks/<id>.lock` | Data directory | Multi-window registry: live window entries (pid, workspace, title, start time), restore workspace list, one-slot focus request, locked read-modify-write and per-window lifetime locks |
| `window-start-<pid>.json` | Data directory | One-shot open requests a new window process consumes at `State` startup |
| `debug-state.json`, `crash.json`, `onboarding.json`, `pet.json`, `updates.json` | Data directory | Debug session state, local crash record, onboarding, pet, update check |
| `exports/` | Data directory | Default target for `/export` |
| `browser-screenshots/` | Data directory | Default output for `/browser shot` |
| `.lumen/hooks.json` | Workspace | Lifecycle hooks; trust-gated |
| `.lumen/repo.json` | Workspace (repository root) | Per-repository workspace creation settings; setup script trust-gated |
| `.lumen/plugins/<name>/lumen-plugin.json` | Workspace or data directory `plugins/` | Plugin manifest |
| `.lumen/notes/` | Workspace | Notes |
| `.lumen/launch.json`, `.lumen/tasks.json` | Workspace | Debug launch configurations and tasks (`.vscode/` is also searched) |
| `.worktreeinclude` | Workspace | Paths copied into a new worktree |

## Windows and shared state

Desktop windows are separate processes sharing one data directory. Each desktop `State` registers a `windows.json` entry at startup and holds an advisory OS lock on `window-locks/<id>.lock` until it drops. Every registry write takes `windows.lock` (2 s timeout), reads the file, applies the change (register, workspace switch, focus request, restore clear) and replaces `windows.json` by atomic rename; readers never take the lock. A window's tick refreshes its cached view by comparing `(mtime, len)` every 750 ms, consumes a focus request aimed at itself and raises the window, and notices windows that closed by testing their lock files. Workspace ownership compares canonical paths. `preferences.json` is replaced atomically without a lock (last writer wins); `sessions.json` keeps its merge-on-save behaviour under `sessions.lock`.

## `sessions.json` schema

`Store<'a, S>` in `persist/store.rs` declares reads and writes once. Field order is disk order, pinned byte-for-byte by `tests/persist_golden.rs`.

### Versions

| Version | Change |
| --- | --- |
| 0 | No IDs (assigned on load) |
| 1–2 | Pre-dock-tree layouts |
| 3 | Current layout baseline golden fixture |
| 4 | Default tool approval changed from `auto` to `ask`. Earlier stores storing `auto` migrate to `ask` with a notice |

Older versions are upgraded by `migrate`. Stores written by a newer build are left intact and backed up before overwrite.

### Write path

1. `save()` records a request time. Desktop debounces for 400 ms; headless and tests write immediately.
2. The `save_worker` slot acquires `sessions.lock` and hands the write to the writer thread. Lock retry lasts up to 5 s. One write is in flight at a time; requests arriving meanwhile coalesce into the next write.
3. A save fingerprints each session in one pass, re-encodes only changed sessions, and builds a delta line: changed sessions whose unchanged message prefix matches are encoded as patches (`id`, unchanged `prefix` length, metadata, appended messages); new or fully rewritten sessions are encoded whole. The delta also carries session order and settings.
4. Journal appends open `sessions.log.jsonl`, write the line, flush and `sync_data`. The line is a single JSON record; a torn tail is skipped on recovery.
5. Stores at or below 512 KiB (`SMALL_COMPACT_BYTES`) compact on every save: the snapshot is rewritten atomically and the journal is replaced with a header, a checkpoint and the save's small delta. Larger stores append to the journal until delta bytes reach 4 MiB (`COMPACT_DELTA_BYTES`), a single delta reaches 1 MiB (`LOG_THROTTLE_BYTES`), or a forced checkpoint, then compact.
6. A journal header stores the snapshot digest (`snapshot_digest`: settings digest plus session-list fingerprint). Compaction appends the save's delta to the old journal first, writes the new `sessions.json` and new journal atomically, and keeps the old journal as `.1`. A crash between steps recovers the latest complete state from whichever file is newer.
7. Snapshot and journal writes go to a unique sibling temp file, `sync_all`, rename over the target, then directory fsync. Permission bits of the replaced file are kept.

### Read path

- Files up to 8 MiB are parsed in memory. Larger files stream-parse the top-level `sessions` array in chunks and run batched `from_slice` on up to 8 threads.
- When a journal header names the loaded snapshot's digest, the parser skips the recovery checkpoint without holding it and replays only the delta lines (patches and whole sessions) into the snapshot.
- When the header names another snapshot (a crash between snapshot and journal replacement) or the snapshot is damaged, the journal's own checkpoint and deltas recover the state. `sessions.json` is quarantined as `.corrupt-<timestamp>` when unreadable.
- A legacy `sessions.json` without a journal loads unchanged; the first save writes the snapshot and journal (schema migration from v3/v4 happens on load).
- Store size cap: `MAX_STORE_BYTES` = 256 MiB.
- Log fallback reads lines backwards and does not read the whole store text into memory; a journal line over the cap is skipped like a torn one.

### Benchmark

`cargo test --release -p lumen-state --lib persist_journal::bench_incremental_save_at_50k_messages -- --ignored --nocapture`

| Measure (50,000 × 400 B session, 27.7 MB snapshot) | Before | After |
| --- | --- | --- |
| One-message save, synchronous median | 107.9 ms (full `sessions.json` rewrite) | 15.1 ms median, 23.0 ms max over 8 saves |
| Snapshot bytes written per one-message save | 27.7 MB | 0 B |
| Journal delta bytes per one-message save | — | about 1.7 KB |
| Full compaction (snapshot plus journal checkpoint) | — | 107.8 ms |
| First save (snapshot plus journal checkpoint) | about 108 ms | 153.9 ms |

The before figure is the previous full-rewrite measurement; the after figures are from the ignored benchmark above on the reference machine. Incremental saves still fingerprint the changed session and sync the journal; the compaction path keeps the same atomic rewrite cost as the old snapshot write.

### Typed errors

Persistence helpers, file-explorer operations and git commands return small hand-written error enums (`ReadFailure`, `LoadFailure`, `SplitFailure`, `FileOpError`, `GitStatusError`, `GitError`, `WorktreeError`, `ConflictError`, `NotesSaveError`) with `Display` and `std::error::Error`. Their `Display` text is the same user-visible message the previous `String` errors carried.

### Multi-process merge

- `SessionSync` keeps a fingerprint snapshot of each session at the last load, ingest, or write.
- The store stamp covers both `sessions.json` and `sessions.log.jsonl`; either changing triggers a read.
- When another process changes the on-disk store and a local session's fingerprint still matches its snapshot, the disk copy is an external edit and is merged. Sessions deleted locally stay deleted.
- External store reads run on a worker and land on `tick`.
- An external merge keeps cold sessions' spill files instead of re-hydrating them.

## Cold transcripts

Long sessions leave memory when nobody is looking at them. `sessions.json` format and contents stay unchanged; only the in-memory copy changes.

| Condition or constant | Value |
| --- | --- |
| Minimum messages to go cold | 2,000 (`COLD_MIN_MESSAGES`) |
| Idle threshold | 120 s (`COLD_IDLE_SECS`) |
| Eviction check interval | 10 s (`COLD_CHECK_INTERVAL`) |
| Spill path | `<data dir>/transcripts/<pid>/` |
| Stale folder cleanup | 24 h |

- A spill file is the session's already cached JSON text. The in-memory copy empties `messages` and keeps a stub with title, badge, unread flag, and `updated`.
- A save splices the spill text into the store.
- Selecting the session, changing its stub, merging an external store, or losing the spill file hydrates it back.
- In stub state `Session::messages` is empty and `State::cold_message_count` holds the real count. Quick Open uses `cold_preview`; sidebar search matches title only. The model context (latest 24) reads only the active session and never a cold one.
- 50,000 × 400 B session: resident memory 59,136,385 B → 139 B, RSS 126,624 → 76,672 KiB.

## Event log and recovery

- `sessions.log.jsonl` is the incremental journal: a header, a full recovery checkpoint, and delta lines carrying session patches, whole changed sessions, order, and settings.
- Compaction replaces the journal with a fresh header and checkpoint; the previous journal stays as `.1`.
- The journal, per-session cache, patches and 400 ms debounce write about 1.7 KB per one-message save on a 27.7 MB store; the old full rewrite wrote the whole store each time.
- A panic leaves `crash.json` in the data directory; opt-in crash reports are stored under `crashes/` and telemetry events under `telemetry/`. Upload happens only when opted in and an endpoint is configured.
- Desktop `Drop` flushes pending saves. Signal termination can lose the last 400 ms of the debounce window.

## Settings files

- `preferences.json` holds only settings without a slot in the session store schema. A corrupt file is preserved as `.corrupt` and defaults are used. Max 64 KiB.
- `keybindings.json` max 1 MiB. Unknown action IDs, non-rebindable actions, and invalid chords are reported as diagnostics. An empty list disables an action; an absent ID keeps its defaults.
- MCP, hook, and plugin trust: see [security.md](security.md).

## Atomic and private writes

`lumen_core::fsutil` is the single write path for durable user data.

| Function | Behavior |
| --- | --- |
| `write_atomic` | Unique sibling temp file → `sync_all` → rename → directory fsync. Keeps replaced file permission bits; removes the temp file on failure |
| `write_private` | Creates owner-only (0600) from the first byte, then atomically replaces |
| `write_private_with` | Streams large stores while keeping 0600 |
| `ensure_private_dir` | Creates or tightens a directory to 0700 |
| `preserve_corrupt` | Moves a corrupt file to a timestamped `.corrupt` copy |

Users of this path: session store and settings, `keybindings.json`, agent catalog, quick commands, automations/projects/plugin trust, notifications/companion devices, approvals, snapshots and actions, browser history and annotations, terminal scrollback store, editor debug state, review notes, `crash.json`, `updates.json`, remote host key, password and `authorized_keys`, built-in tools `write_file`/`replace_in_file`, workspace search replace and undo, git conflict resolution, notes, screenshots, exports, and XDG trash records.

Deliberately not atomic: disposable scratch files under the OS temp directory (git patch and path lists), the font scan cache (a torn cache is discarded and rebuilt), and `--tree` output (caller-owned).

## Plugins

- Manifest name is `lumen-plugin.json`. Discovery looks in workspace `.lumen/plugins/<name>/` and data directory `plugins/<name>/`; `LUMEN_PLUGIN_DIR` overrides.
- The trust fingerprint covers the manifest SHA-256, the rest of the plugin directory, and the repository path for repository plugins. Trust and enabling are separate; only active plugins contribute command aliases, hooks, and MCP servers.
