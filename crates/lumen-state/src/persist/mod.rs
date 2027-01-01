//! Session store, draft sidecar, append-only log and external-sync handling.
//!
//! - `store`: the on-disk schema and the per-session serialization cache.
//! - `stream`: the store and log are streamed from the cached blobs, never built as one string.
//! - `read`: the store is parsed from the file (streamed above 8 MiB), not from a copy of its text.
//! - `log`: checkpoint + delta recovery log records.
//! - this file: `State`'s load/save/sync behaviour.

mod drafts;
mod sync;

pub(crate) mod cold;
#[cfg(test)]
mod companion_tests;
#[cfg(test)]
mod edge_tests;
#[cfg(test)]
mod future_tests;
mod journal;
mod log;
mod read;
mod save;
mod shared;
mod store;
mod writer;
mod ws_state;

use lumen_core::fsutil::SharedFile;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use lumen_provider::Effort;

use lumen_core::fsutil::{ensure_private_dir, write_private};
use lumen_core::jobs::{Job, JobPoll};
use lumen_core::session::{Session, merge_sessions, session_fingerprint};
use lumen_core::tabs::{TabKind, TabModel};
use lumen_core::timeutil::now_secs;
use lumen_core::workbench::Workbench;
use lumen_integrations::keepawake::KeepAwakeMode;

use crate::INBOX_TAB;
use crate::SETTINGS_TAB;
use crate::State;
use crate::approvals::ApprovalMode;
use crate::status::StatusMessage;
use crate::types::FocusArea;
use crate::util::clamp_boundary;
use crate::util::plain_path_text;

use self::read::{LoadFailure, parse_persisted};
use self::store::PERSIST_VERSION;
pub(crate) use self::store::{
    Persisted, SessionsCache, default_inspector_width, default_sidebar_width,
};
pub use self::writer::SaveStatus;
pub(crate) use self::ws_state::WorkspaceSession;
pub(crate) use self::ws_state::key as ws_key;

/// Most encoded transcript text kept after a snapshot is written; the rest is encoded again at
/// the next one. Histories below this are never encoded twice.
pub(super) const KEEP_BLOB_BYTES: usize = 32 * 1024 * 1024;

/// Age past which a temporary file of the store is a killed save's.
const STALE_TEMP: Duration = Duration::from_secs(24 * 60 * 60);

/// Sidecar holding the unsent composer draft (see `State::save_draft`).
pub(super) const DRAFT_FILE: &str = "draft.json";

/// Largest draft sidecar read back. Drafts are one composer's text; a huge file is a runaway
/// writer or a hostile replacement, not a draft.
pub(crate) const MAX_DRAFT_BYTES: u64 = 1024 * 1024;

/// A delta at least this large compacts the journal instead of appending.
const LOG_THROTTLE_BYTES: usize = 1024 * 1024;

/// Rotate the append-only log once it has grown this much (at least) past its last checkpoint.
const LOG_ROTATE_BYTES: u64 = 4 * 1024 * 1024;

/// Idle delay before the composer draft is written to disk.
pub(super) const DRAFT_AUTOSAVE_DELAY: Duration = Duration::from_millis(650);

/// Longest a requested save may wait before the tick writes it (desktop builds).
///
/// Bursts of `save()` calls (turn finish, tab and settings changes) collapse into one write.
/// A crash loses at most this much; a normal exit flushes in `Drop`.
pub(crate) const SAVE_DEBOUNCE: Duration = Duration::from_millis(400);

/// Bookkeeping for merging `sessions.json` written by other Lumen processes.
///
/// `synced` maps every session id to its fingerprint as of the last load, ingest or
/// write. A session whose current fingerprint equals its synced one has not been
/// touched locally, so a different on-disk copy is an external edit; an id that is
/// in `synced` but no longer in memory was deleted locally.
pub(super) struct SessionSync {
    pub(super) synced: HashMap<String, u64>,
    pub(super) stamp: StoreStamp,
    pub(super) last_poll: Option<Instant>,
    /// A read of the store another process wrote, running off the UI thread.
    pub(super) read: Option<ExternalRead>,
    /// What `read` runs (replaced by tests with a gated reader).
    pub(super) reader: fn(&Path) -> Option<Persisted>,
    /// The fields windows share, as the store last held them.
    shared: shared::SharedFields,
    /// Those of the write in flight.
    writing_shared: Option<shared::SharedFields>,
    /// Recent folders only another window has opened; that window offers them to phones.
    pub(crate) adopted_recent: HashSet<String>,
}

impl Default for SessionSync {
    fn default() -> Self {
        Self {
            synced: HashMap::new(),
            stamp: StoreStamp::default(),
            last_poll: None,
            read: None,
            reader: read_persisted,
            shared: shared::SharedFields::default(),
            writing_shared: None,
            adopted_recent: HashSet::new(),
        }
    }
}

/// The stamps of the snapshot and the journal: either changing means another process wrote.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct StoreStamp {
    pub(super) store: Option<(SystemTime, u64)>,
    pub(super) log: Option<(SystemTime, u64)>,
}

/// A store read in flight: the stamp it was started for, and the stamp the state had then.
pub(super) struct ExternalRead {
    job: Job<Option<Persisted>>,
    stamp: StoreStamp,
    base: StoreStamp,
}

/// The size a session store is comfortable at. A larger one still loads; General settings'
/// history notice asks the person to delete chats at about three quarters of it.
const SENSIBLE_STORE_BYTES: u64 = 256 * 1024 * 1024;

/// Guard against a runaway file (a broken writer, a hostile replacement): a session store or log
/// past this is never read into memory. Far above [`SENSIBLE_STORE_BYTES`], so a history Lumen
/// wrote itself is not set aside for having grown.
pub(crate) const MAX_STORE_BYTES: u64 = 8 * SENSIBLE_STORE_BYTES;

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Set while [`State::unsaved`] builds its state on this thread.
    pub(crate) static BUILDS_UNSAVED: Cell<bool> = const { Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    /// Stands in for [`SENSIBLE_STORE_BYTES`], so size tests stay small.
    pub(crate) static TEST_SENSIBLE_BYTES: Cell<Option<u64>> = const { Cell::new(None) };
}

/// [`MAX_STORE_BYTES`], scaled down by a test that set [`TEST_SENSIBLE_BYTES`].
pub(crate) fn store_guard_bytes() -> u64 {
    #[cfg(test)]
    if let Some(sensible) = TEST_SENSIBLE_BYTES.get() {
        return sensible * (MAX_STORE_BYTES / SENSIBLE_STORE_BYTES);
    }
    MAX_STORE_BYTES
}

/// Why [`read_capped_at`] returned nothing.
#[derive(Debug)]
pub(crate) enum ReadFailure {
    Unreadable,
    TooLarge,
}

/// Read a small sidecar store as text, refusing one past `cap` bytes before reading a byte.
pub(crate) fn read_capped_at(path: &Path, cap: u64) -> Result<String, ReadFailure> {
    let size = fs::metadata(path)
        .map_err(|_unreadable| ReadFailure::Unreadable)?
        .len();
    if size > cap {
        return Err(ReadFailure::TooLarge);
    }
    fs::read_to_string(path).map_err(|_unreadable| ReadFailure::Unreadable)
}

/// Parse the session store at `path`; `None` when it is unreadable, too large or damaged.
pub(crate) fn read_persisted(path: &Path) -> Option<Persisted> {
    parse_persisted(path).ok()
}

/// How long a save waits for the store lock before merging without it.
const STORE_LOCK_TIMEOUT: Duration = Duration::from_secs(5);

const STORE_LOCK_FILE: &str = lumen_core::paths::SESSIONS_LOCK_FILE;

/// Desktop poll interval for sessions written by other Lumen processes.
pub(super) const EXTERNAL_SESSION_POLL: Duration = Duration::from_millis(750);

/// Counters for persistence work, read by tests and diagnostics.
#[derive(Default)]
pub(super) struct SaveStats {
    /// `save()` calls, including those coalesced into a later write.
    pub(super) requests: Cell<u64>,
    pub(super) calls: Cell<u64>,
    pub(super) session_serializations: Cell<u64>,
    pub(super) main_writes: Cell<u64>,
    pub(super) draft_writes: Cell<u64>,
    /// The last draft write failed (the composer shows its not-saved mark).
    pub(super) draft_failed: Cell<bool>,
    pub(super) log_appends: Cell<u64>,
    /// Bytes written to the main store / the append-only log (write amplification probe).
    pub(super) main_bytes: Cell<u64>,
    pub(super) log_bytes: Cell<u64>,
}

/// [`plain_path_text`] over the workspace keys of a saved map.
fn plain_keys<V>(saved: HashMap<String, V>) -> HashMap<String, V> {
    saved
        .into_iter()
        .map(|(key, value)| (plain_path_text(key), value))
        .collect()
}

impl State {
    /// Remove the temporary files a killed save left beside the store: each is a full copy.
    /// Only day-old ones, so a write in flight is never touched.
    fn sweep_stale_temps(&self) {
        let names = [
            self.store.path.file_name(),
            self.store.log_path.file_name(),
            Some(lumen_core::paths::COMPANION_STATE_FILE.as_ref()),
            Some(DRAFT_FILE.as_ref()),
        ];
        let Some(entries) = self
            .store
            .path
            .parent()
            .and_then(|parent| fs::read_dir(parent).ok())
        else {
            return;
        };
        for entry in entries.flatten() {
            let file = entry.file_name();
            let Some((target, _)) = file.to_str().and_then(|file| file.split_once(".tmp-")) else {
                continue;
            };
            let stale = names.iter().flatten().any(|name| *name == target)
                && entry
                    .metadata()
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|written| written.elapsed().ok())
                    .is_some_and(|age| age >= STALE_TEMP);
            if stale {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    pub(super) fn load(&mut self) -> bool {
        self.sweep_stale_temps();
        // Before anything is parsed: what follows may fail on what a newer build wrote.
        self.keep_newer_store();
        let persisted = match parse_persisted(&self.store.path) {
            Ok(persisted) => persisted,
            Err(LoadFailure::Missing) => return self.load_log_fallback(false),
            Err(LoadFailure::Unreadable) => return self.load_without_store(),
            // Too large to trust: set it aside like any damaged store.
            Err(failure) => {
                if let LoadFailure::TooLarge(size) = failure {
                    self.host.note(lumen_i18n::tr_with(
                        "korean.msg.the_session_store_is_mib_past_the_mib_lu",
                        &[("a1", &(size >> 20)), ("a2", &(store_guard_bytes() >> 20))],
                    ));
                }
                let aside = quarantine(&self.store.path);
                let shown = aside.as_deref().map_or_else(
                    || lumen_i18n::tr("korean.msg.it_could_not_be_moved"),
                    |p| p.display().to_string(),
                );
                if self.load_log_fallback(true) {
                    self.status = StatusMessage::info(lumen_i18n::tr_with(
                        "korean.msg.recovered_from_append_only_log_after_unr",
                        &[("shown", &shown)],
                    ));
                    self.host.note(lumen_i18n::tr_with(
                        "korean.msg.the_session_store_could_not_be_read_your",
                        &[("shown", &shown)],
                    ));
                    return true;
                }
                self.status = StatusMessage::info(lumen_i18n::tr_with(
                    "korean.msg.recovered_from_unreadable_session_store",
                    &[("shown", &shown)],
                ));
                self.host.note(lumen_i18n::tr_with(
                    "korean.msg.the_session_store_could_not_be_read_and",
                    &[("shown", &shown)],
                ));
                return false;
            }
        };
        let loaded = self.apply_persisted(persisted);
        if loaded {
            self.seed_store_cache();
        }
        loaded
    }

    /// Keep an untouched copy of a store a newer build wrote, before the first overwrite.
    fn keep_newer_store(&mut self) {
        let Some(version) = stored_version(&self.store.path).filter(|v| *v > PERSIST_VERSION)
        else {
            return;
        };
        let backup = self
            .store
            .path
            .with_extension(format!("json.v{version}.bak"));
        if !backup.exists() {
            let _ = fs::copy(&self.store.path, &backup);
        }
        self.status = StatusMessage::info(lumen_i18n::tr_with(
            "korean.msg.store_was_written_by_a_newer_lumen_v_bac",
            &[("version", &version), ("path", &backup.display())],
        ));
    }

    /// The store is there but cannot be read: neither it nor the log is replaced until a later
    /// start reads it.
    fn load_without_store(&mut self) -> bool {
        lumen_core::fsutil::hold(&self.store.path);
        lumen_core::fsutil::hold(&self.store.log_path);
        let note = lumen_i18n::tr_with(
            "state.store.unreadable",
            &[("path", &self.store.path.display())],
        );
        self.status = StatusMessage::error(note.clone());
        self.host.note(note);
        self.load_log_fallback(false)
    }

    fn load_log_fallback(&mut self, corrupt: bool) -> bool {
        let rotated = PathBuf::from(format!("{}.1", self.store.log_path.display()));
        let paths = [self.store.log_path.clone(), rotated];
        // Newest lines first, read backwards: a log of tens of MiB costs what its last
        // checkpoint and the deltas after it cost, and a line past the store guard is skipped
        // without being held. A full checkpoint of a large store stays well below it.
        let max_line = usize::try_from(store_guard_bytes()).unwrap_or(usize::MAX);
        for path in &paths {
            let Ok(lines) =
                fs::File::open(path).and_then(|file| log::ReverseLines::new(file, max_line))
            else {
                continue;
            };
            if log::recover_lines(lines, |store| {
                let loaded = self.apply_persisted(store);
                if loaded {
                    self.seed_store_cache();
                }
                loaded
            }) {
                if corrupt {
                    self.status = StatusMessage::info(lumen_i18n::tr(
                        "korean.msg.recovered_from_append_only_session_log",
                    ));
                }
                return true;
            }
        }
        false
    }

    fn restore_ui_prefs(&mut self, persisted: &Persisted) {
        self.app.theme_dark = persisted.theme_dark;
        self.composer.draft = persisted.draft.clone().into_owned();
        self.composer.cursor = clamp_boundary(&self.composer.draft, persisted.cursor);
        self.layout.sidebar_open = persisted.sidebar_open;
        self.layout.sidebar_width = persisted.sidebar_width.clamp(220.0, 500.0);
        self.layout.inspector_open = persisted.inspector_open;
        self.layout.inspector_width = persisted.inspector_width.clamp(220.0, 480.0);
        self.layout.inspector_wide = persisted.inspector_wide;
        if let Some(tab) = crate::InspectorTab::parse(&persisted.inspector_tab) {
            self.scm.tab = tab;
        }
        self.app.keys.zoom = if persisted.ui_zoom.is_finite() {
            persisted
                .ui_zoom
                .clamp(crate::keymap::ZOOM_MIN, crate::keymap::ZOOM_MAX)
        } else {
            1.0
        };
    }

    /// Earlier versions chose the entry without tools by themselves: move such a choice once,
    /// unless the person picked it (`picked`).
    fn adopt_tool_model(&mut self, picked: bool) {
        self.models.chat_only_picked = picked;
        if !picked
            && self.models.provider == "opengateway"
            && self
                .models
                .providers
                .find("lumen-native", &self.models.model)
                .is_some()
        {
            self.models.provider = "lumen-native".to_owned();
        }
    }

    pub(super) fn ensure_session_ids(&mut self) {
        self.chats.ensure_ids();
    }

    fn apply_persisted(&mut self, mut persisted: Persisted) -> bool {
        if persisted.sessions.is_empty() {
            return false;
        }
        self.restore_ui_prefs(&persisted);
        self.store.extra = std::mem::take(persisted.extra.to_mut());
        self.chats.sessions = persisted.sessions;
        self.chats.active = persisted
            .active
            .min(self.chats.sessions.len().saturating_sub(1));
        if !persisted.provider.is_empty() && !persisted.model.is_empty() {
            self.models.provider = persisted.provider.into_owned();
            self.models.model = persisted.model.into_owned();
        }
        self.adopt_tool_model(persisted.tool_models);
        if let Some(effort) = Effort::parse(&persisted.effort) {
            self.models.effort = effort;
        }
        self.restore_mode(&persisted.mode);
        self.chats.total_tokens = persisted.total_tokens;
        self.chats.total_cost = persisted.total_cost;
        if !persisted.cwd.is_empty() && Path::new(&*persisted.cwd).is_dir() {
            self.ws.cwd = PathBuf::from(plain_path_text(persisted.cwd.into_owned()));
        }
        self.chats.load_serial(persisted.counter);
        if let Some(mode) = KeepAwakeMode::parse(&persisted.keepawake) {
            self.attention.keepawake_mode = mode;
        }
        self.attention.notifications = persisted.notify;
        let mut primary = if let Some(tabs) = persisted.tabs {
            tabs.into_owned()
        } else {
            let active_id = self
                .active_session()
                .map(|s| s.id.clone())
                .unwrap_or_default();
            let mut tabs = TabModel::new(active_id);
            for id in &persisted.open_tabs {
                // Settings, Inbox and Tasks are destinations now, not tabs.
                if [SETTINGS_TAB, INBOX_TAB, crate::TASKS_TAB].contains(&id.as_str()) {
                    continue;
                }
                if id == crate::PULL_REQUEST_TAB {
                    tabs.open_special(TabKind::PullRequest);
                } else {
                    tabs.ensure_session(id);
                }
            }
            let active_id = self
                .active_session()
                .map(|s| s.id.clone())
                .unwrap_or_default();
            if !active_id.is_empty() {
                tabs.open_session(&active_id);
            }
            tabs
        };
        // A diff and the browser page do not survive a restart: only their open state did.
        primary
            .tabs
            .retain(|tab| !matches!(tab, TabKind::Diff | TabKind::Browser));
        primary
            .pinned
            .retain(|tab| !matches!(tab, TabKind::Diff | TabKind::Browser));
        self.host.sample_data = persisted.sample_data;
        let dock = persisted.dock.into_owned();
        let area = match &*persisted.focus {
            "Files" => FocusArea::Files,
            "Viewer" => FocusArea::Viewer,
            "Terminal" => FocusArea::Terminal,
            _ => FocusArea::Chat,
        };
        // The persisted tabs, panes and focus are untrusted input: restoring repairs duplicates,
        // dangling panes, unknown sessions and an impossible focus.
        let session_ids: Vec<String> = self.chats.sessions.iter().map(|s| s.id.clone()).collect();
        self.layout.bench = Workbench::restore(primary, dock, area, &session_ids);
        self.drop_destination_tabs();
        self.restore_split_diff(persisted.split_diff);
        self.sync_browser_pane();
        if let Some(mode) = ApprovalMode::parse(&persisted.approval) {
            self.chat.approval_mode = mode;
        }
        self.ws.recent_files = persisted.recent_files.into_owned();
        let recent = persisted.recent_workspaces.into_owned();
        self.ws.recent_workspaces = recent.into_iter().map(plain_path_text).collect();
        self.attention.inbox = persisted.inbox.into_owned();
        let muted = persisted.muted_workspaces.into_owned();
        self.attention
            .load_muted(muted.into_iter().map(plain_path_text).collect());
        self.ws.workspace_meta = plain_keys(persisted.workspace_meta.into_owned());
        let mut workspace_sessions = plain_keys(persisted.workspace_sessions.into_owned());
        workspace_sessions.remove(&ws_state::key(&self.ws.cwd));
        self.ws.workspace_sessions = workspace_sessions;
        self.ws.workspace_attached = true;
        self.code.diag.completed = persisted.diag_completed;
        self.code.vim_mode = persisted.vim_mode;
        self.code.format_on_save = persisted.format_on_save;
        self.transcript.hide_turn_diffs = persisted.hide_turn_diffs;
        self.code.remote_schemas = persisted.remote_schemas;
        self.composer.draft_dirty = false;
        if !persisted.viewer_path.is_empty() {
            self.files.tree.viewer_restore_path = persisted.viewer_path.into_owned();
            self.ws.restore_scroll = Some(persisted.viewer_scroll.max(0.0));
        }
        if !persisted.open_buffers.is_empty() {
            let cursor = (persisted.viewer_cursor > 0).then_some(persisted.viewer_cursor);
            let buffers = persisted.open_buffers;
            self.seed_restore_buffers(buffers, cursor);
        }
        self.restore_split_editor(persisted.split_editor);
        self.store.session_sync.shared = shared::SharedFields::of(self);
        self.chats.assign_missing_ids();
        true
    }
}

/// Longest wait on exit for the agents asked something outside a turn to be gone.
const AGENT_END_WAIT: Duration = Duration::from_secs(5);

impl Drop for State {
    /// A normal exit disconnects a live debug session and writes what the debounce was still
    /// holding back.
    fn drop(&mut self) {
        // Told first, so that the agents leave while the rest is written; waited for last.
        self.models.agent_options.calls.stop();
        self.orchestration_quit();
        self.interrupt_turn_for_exit();
        self.debug_quit();
        self.flush_saves();
        // A termination signal cannot ask: say what did not reach the disk.
        if let SaveStatus::Failed(reason) = self.save_status() {
            eprintln!("lumen: could not save: {reason}");
        }
        self.backup_unsaved_buffers();
        if !self.store.session_only_writer {
            // Lands a background draft write and writes a draft typed after the last autosave.
            self.save_draft();
        }
        self.remove_spill_dir();
        self.models.agent_options.calls.end(AGENT_END_WAIT);
        self.orchestration_quit_done();
    }
}

/// The `version` a store starts with (the field is written first).
fn stored_version(path: &Path) -> Option<u32> {
    use std::io::Read as _;
    let mut head = [0_u8; 32];
    let read = fs::File::open(path).ok()?.read(&mut head).ok()?;
    let head = std::str::from_utf8(&head[..read]).ok()?;
    let digits = head
        .trim_start()
        .strip_prefix("{\"version\":")?
        .trim_start();
    let end = digits.find(|c: char| !c.is_ascii_digit())?;
    digits[..end].parse().ok()
}

/// Set a damaged store aside as `<name>.corrupt-<unix seconds>` (renamed, never copied or
/// deleted, so even a huge file costs nothing and nothing is lost). The new path, or `None` when
/// it could not be moved.
fn quarantine(path: &Path) -> Option<PathBuf> {
    let stamp = now_secs();
    (0..100).find_map(|attempt| {
        let suffix = if attempt == 0 {
            format!("corrupt-{stamp}")
        } else {
            format!("corrupt-{stamp}-{attempt}")
        };
        let target = path.with_extension(format!("json.{suffix}"));
        (!target.exists() && fs::rename(path, &target).is_ok()).then_some(target)
    })
}

/// Where and how the session store is written: paths, digests, debounce, log state.
pub(crate) struct PersistState {
    /// Test builds only: nothing of this store is ever written (see [`State::unsaved`]).
    #[cfg(any(test, feature = "test-support"))]
    unsaved: bool,
    pub(crate) path: PathBuf,
    pub(crate) log_path: PathBuf,
    /// Top-level fields of the store this build does not know, written back as they were.
    pub(crate) extra: lumen_core::lenient::Extra,
    pub(crate) saved_digest: Cell<u64>,
    pub(crate) saved_companion_digest: Cell<u64>,
    /// This window's share of the phone snapshot.
    companion: Arc<lumen_companion::snapshot_share::CompanionShare>,
    /// Size of the last snapshot (`sessions.json`) and delta bytes appended since it.
    pub(crate) snapshot_bytes: Cell<u64>,
    pub(crate) journal_delta_bytes: Cell<u64>,
    /// True when the journal header names the current snapshot, so deltas can append to it.
    pub(crate) journal_ready: Cell<bool>,
    pub(crate) saved_draft_digest: Cell<u64>,
    pub(crate) sessions_cache: std::cell::RefCell<SessionsCache>,
    pub(crate) save_stats: SaveStats,
    pub(crate) save_debounce: Duration,
    /// Time source of the debounce and the external-session poll; tests freeze it.
    pub(crate) clock: crate::clock::Clock,
    pub(crate) save_requested: Option<Instant>,
    pub(crate) log_checkpoint_due: Cell<bool>,
    /// Purged sessions whose text may still be in the journals or a copy of the store.
    purge_requested: Vec<String>,
    /// Those the write in flight takes out.
    purge_in_flight: Vec<String>,
    pub(crate) session_sync: SessionSync,
    pub(crate) session_only_writer: bool,
    pub(crate) last_log_append: Cell<Option<Instant>>,
    /// When the cold-transcript eviction pass last ran.
    pub(crate) last_cold_check: Cell<Option<Instant>>,
    /// The cold-transcript spill write running on a worker.
    pub(crate) spill_job: Option<cold::PendingSpill>,
    /// The idle draft write running on a worker, with the digest it records once written.
    pub(crate) draft_write: std::cell::RefCell<Option<(Job<bool>, u64)>>,
    /// The workbench as of the last save request (see `save_if_workbench_changed`).
    pub(crate) bench_seen: Workbench,
    /// This state's own folder under `transcripts/`: two states in one process must not share
    /// spill files, or dropping one would delete the other's cold transcripts.
    pub(crate) spill_subdir: String,
    /// The store writer thread (desktop saves; started on first use).
    writer: Option<writer::SaveWorker>,
    pub(super) save_status: SaveStatus,
    /// Since when another process has held the store lock.
    pub(super) lock_wait_since: Option<Instant>,
    /// Wait before the next retry after a failed write (doubles, capped).
    pub(super) save_backoff: Duration,
    /// Longest a save waits for another process's store lock before merging without it.
    /// Tests sharing one data dir from many threads raise it so a starved holder cannot time out.
    pub(super) lock_timeout: Duration,
}

static SPILL_SEQ: AtomicU64 = AtomicU64::new(0);

impl PersistState {
    pub(crate) fn new(path: PathBuf, log_path: PathBuf) -> Self {
        let data_dir = path.parent().unwrap_or(Path::new("."));
        Self {
            #[cfg(any(test, feature = "test-support"))]
            unsaved: BUILDS_UNSAVED.get(),
            extra: Default::default(),
            companion: Arc::new(lumen_companion::snapshot_share::CompanionShare::new(
                data_dir,
            )),
            path,
            log_path,
            saved_digest: Cell::new(0),
            saved_companion_digest: Cell::new(0),
            snapshot_bytes: Cell::new(0),
            journal_delta_bytes: Cell::new(0),
            journal_ready: Cell::new(false),
            saved_draft_digest: Cell::new(0),
            sessions_cache: Default::default(),
            save_stats: SaveStats::default(),
            // Zero writes immediately; the desktop app sets `SAVE_DEBOUNCE`.
            save_debounce: Duration::ZERO,
            clock: Default::default(),
            save_requested: None,
            log_checkpoint_due: Cell::new(true),
            purge_requested: Vec::new(),
            purge_in_flight: Vec::new(),
            session_sync: SessionSync::default(),
            session_only_writer: false,
            last_log_append: Cell::new(None),
            last_cold_check: Cell::new(None),
            spill_job: None,
            draft_write: Default::default(),
            bench_seen: Workbench::empty(),
            spill_subdir: format!(
                "{}-{}",
                std::process::id(),
                SPILL_SEQ.fetch_add(1, Ordering::Relaxed)
            ),
            writer: None,
            save_status: SaveStatus::Idle,
            lock_wait_since: None,
            save_backoff: Duration::ZERO,
            lock_timeout: STORE_LOCK_TIMEOUT,
        }
    }

    /// Whether the session store, the phone snapshot and the draft stay in memory. Always
    /// `false` in a shipped build, which has neither the field nor a way to set it.
    pub(crate) fn unsaved(&self) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        return self.unsaved;
        #[cfg(not(any(test, feature = "test-support")))]
        false
    }
}

/// A settings file that other windows write too, kept in step through its [`SharedFile`].
pub(crate) trait SharedSettings: serde::Serialize + Sized {
    /// The file's name inside the data directory.
    const FILE: &'static str;
    /// The largest file that is read.
    const MAX_BYTES: u64;

    fn shared_file(&mut self) -> &mut SharedFile;

    fn parse(text: &str) -> Option<Self>;

    /// Write the settings, keeping what other windows changed since they were last read.
    fn save(&mut self, dir: &Path) -> Result<(), String> {
        let mut file = std::mem::take(self.shared_file());
        let saved = file.save(&dir.join(Self::FILE), Self::MAX_BYTES, self, Self::parse);
        *self.shared_file() = file;
        saved.map_err(|err| err.to_string())
    }

    /// Take over what another window saved; true when something changed.
    fn refresh(&mut self, dir: &Path) -> bool {
        let mut file = std::mem::take(self.shared_file());
        let changed = file.refresh(&dir.join(Self::FILE), Self::MAX_BYTES, self, Self::parse);
        *self.shared_file() = file;
        changed
    }
}
