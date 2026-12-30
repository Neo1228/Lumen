# State layout

`State` (`crates/lumen-state`) holds all application state: one sub-struct per concern, in `crates/lumen-state/src/groups/`. The view reads borrowed data through `State` accessors and calls intent methods, so the grouping is private to the crate. Nesting is plain: the borrow checker splits `&self.layout` from `&mut self.chats`, with no `Rc`, `RefCell` or `Box` added.

## Groups

| `State` field | Struct | File | Fields (private) | Concern | Invariant its methods keep |
| --- | --- | --- | --- | --- | --- |
| `chats` | `ChatList` | `chats.rs` | 12 (1) | the session list, the open one, totals, undo buffers and sidebar search | Session ids come from one serial that never goes back. |
| `composer` | `Composer` | `composer.rs` | 13 (0) | the unsent message and everything that feeds it | - |
| `models` | `ModelChoice` | `models.rs` | 10 (1) | provider, model, effort, mode and what the providers report | `providers` must contain the picked model; `ensure_valid_model` repairs it. |
| `chat` | `ChatRuntime` | `chat_runtime.rs` | 10 (2) | running turns, approvals, checkpoints, spend and todos | The todo list carries the workspace and file time it was read at. |
| `transcript` | `Transcript` | `transcript.rs` | 12 (0) | presentation of the open transcript | The row offset and its pixel remainder reset together. |
| `layout` | `Layout` | `layout.rs` | 20 (2) | window size, panes, tabs, focus, drags and list scroll offsets | Peek flags change only through the sidebar and inspector toggles. |
| `frame` | `FrameState` | `frame.rs` | 15 (3) | pointer, hover, open menus and one-shot motion cues | A new hover target restarts the tooltip clock and the seam delay together. |
| `palette` | `Palette` | `palette.rs` | 17 (0) | pickers, Quick Open and Jump with their indexes and jobs | `Palette::close` drops the query. |
| `code` | `CodeTools` | `code.rs` | 10 (0) | the editor buffer, its preferences, LSP, DAP and diagnostics | - |
| `preview` | `Preview` | `preview.rs` | 9 (0) | the viewer, lightbox, browser panel and device screen | The toggles keep rendered and split preview exclusive. |
| `terms` | `Terminals` | `terms.rs` | 6 (0) | shown, split, parked and floating terminals | - |
| `fleet` | `Fleet` | `fleet.rs` | 12 (3) | agents, their CLI catalog, status, history and orchestration | A run id keys its chat and folder; dropping a run drops both. |
| `ws` | `WorkspaceState` | `workspace.rs` | 14 (1) | the open folder, the other workspaces and their lists | Deleting a project takes two presses. |
| `files` | `FileOps` | `files.rs` | 7 (2) | file tree, file jobs, trash and workspace search | A permanent delete needs a second `/rm` within 10 s. |
| `ext` | `Extensions` | `ext.rs` | 4 (2) | plugins and the trust prompts for hooks and MCP | Each pending hook or MCP trust request is announced once. |
| `automation` | `AutomationState` | `automation.rs` | 4 (0) | work that starts without a prompt: automations and bots | - |
| `attention` | `Attention` | `attention.rs` | 7 (2) | inbox, toasts, sounds, keep-awake and the pet | A muted workspace is listed once. |
| `app` | `AppShell` | `app.rs` | 8 (0) | app-wide settings, keys, updates, platform and dialogs | - |
| `host` | `Host` | `host.rs` | 12 (1) | what the hosting process provides: data dir, clipboard, tasks, scene flags | Notices are read once, after the first session exists. |

`status`, `store`, `scm`, `forge`, `pages` and `parts` stay directly on `State`: each is already one struct, or the status line that almost every module writes.

The grouping follows use: of the functions that touch a field, about 70% touch one group only and about 90% at most two.

## Rules

- A new field goes into the group that owns its concern, not onto `State`. Its initial value goes in the same file.
- A rule that ties fields of one group together is a method on that group, and the fields are private to its file. `State` keeps the public method and delegates.
- A method that reads one group belongs on that group, so callers can borrow the other groups at the same time.
- Owner-specific additions still go to `parts.<owner>`.

| New state for | File |
| --- | --- |
| a pane, tab, panel or scroll offset | `groups/layout.rs` |
| a terminal pane | `groups/terms.rs` |
| an agent run or agent CLI | `groups/fleet.rs` |
| a bot connector | `groups/automation.rs` (`BotsUi` owns the running connectors) |

## Combination constraints

| Fields | Constraint | Where it is kept |
| --- | --- | --- |
| seam hover key, entry time, lit flag | Lit only while a seam is hovered. | One `Option<SeamHover>` in `frame`. |
| `layout.sidebar_open`, `sidebar_peek` | Peek matters only on a narrow window. A restore or a test can set `open` alone. | Two bools: only `open` is persisted, and `RawFields` exposes it. |
| `layout.inspector_open`, `inspector_wide`, `inspector_peek` | Independent: `wide` persists while closed, `peek` is the narrow drawer. | Three bools. |
| `preview.viewer_preview`, `viewer_split_preview` | Exclusive through the toggles; restore and scenes assign them separately. | Two bools: `RawFields` exposes `viewer_preview`. |
| `palette.picker`, index, query, results | Index and query matter only while a picker is open. | `Palette::close` drops the query; index is set on open. |
| `chats.searching`, `search`, `search_preedit` | Text matters only while searching. | Callers. |

`Drop for State` runs before any field is dropped, and no field's destructor reads another field, so the declaration order of the groups is free.

## Hot paths

Grouping adds no indirection and no clone: the groups are stored inline, and each rewritten access is the same field offset. Work that runs per streamed event, per row or per poll stays constant there:

- `ChatList::session_position` remembers where it found each id and checks that place first, so direct edits of the list need no upkeep.
- `Attention::is_muted` resolves a path once; the cache empties when the muted list changes or the workspace list is rescanned.
- The workspace list takes approvals, turn folders and other windows' workspaces once (`RowContext`), not per row. A new per-row question that walks rows or locks belongs there.
- `BotsUi::refresh_fingerprint` hashes a revision of the conversation logs, not the logs.

The timing runs behind these are the ignored `*_time` tests next to each.

A `&mut self` method on a group borrows the whole group. A caller that holds a reference into that group must clone first; keep such methods narrow, or pass the value in.

## Channels

A producer that sets its own pace (a remote's output, a child process, a provider stream, a debug adapter) sends through `sync_channel`, so a full queue holds its thread and, behind it, the pipe. Nothing is dropped. An unbounded `channel` is for a producer the user or a single job paces; a comment at the call says why.
