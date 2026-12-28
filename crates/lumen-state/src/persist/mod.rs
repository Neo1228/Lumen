//! Session store, draft sidecar, append-only log and external-sync handling.
//!
//! - `store`: the on-disk schema and the per-session serialization cache.
//! - `stream`: the store and log are streamed from the cached blobs, never built as one string.
//! - `read`: the store is parsed from the file (streamed above 8 MiB), not from a copy of its text.
//! - `log`: checkpoint + delta recovery log records.
//! - this file: `State`'s load/save/sync behaviour.

pub(crate) mod cold;
mod companion;
#[cfg(test)]
mod companion_tests;
#[cfg(test)]
mod edge_tests;
mod journal;
mod log;
mod read;
mod save;
mod scrub;
mod store;
mod stream;
mod writer;
mod ws_state;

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
    Persisted, SessionsCache, default_inspector_width, default_sidebar_width, default_split_ratio,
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
}

impl Default for SessionSync {
    fn default() -> Self {
        Self {
            synced: HashMap::new(),
            stamp: StoreStamp::default(),
            last_poll: None,
            read: None,
            reader: read_persisted,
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

/// Largest session store or log read into memory. A bigger file (a runaway writer, a hostile
/// replacement) is treated as damaged instead of being pulled into RAM.
pub(crate) const MAX_STORE_BYTES: u64 = 256 * 1024 * 1024;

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
        let persisted = match parse_persisted(&self.store.path) {
            Ok(persisted) => persisted,
            Err(LoadFailure::Unreadable) => return self.load_log_fallback(false),
            // Too large to trust: set it aside like any damaged store.
            Err(failure) => {
                if let LoadFailure::TooLarge(size) = failure {
                    self.notices.push(crate::i18n::tr_with(
                        "korean.msg.the_session_store_is_mib_past_the_mib_lu",
                        &[("a1", &(size >> 20)), ("a2", &(MAX_STORE_BYTES >> 20))],
                    ));
                }
                let aside = quarantine(&self.store.path);
                let shown = aside.as_deref().map_or_else(
                    || crate::i18n::tr("korean.msg.it_could_not_be_moved"),
                    |p| p.display().to_string(),
                );
                if self.load_log_fallback(true) {
                    self.status = StatusMessage::info(crate::i18n::tr_with(
                        "korean.msg.recovered_from_append_only_log_after_unr",
                        &[("shown", &shown)],
                    ));
                    self.notices.push(crate::i18n::tr_with(
                        "korean.msg.the_session_store_could_not_be_read_your",
                        &[("shown", &shown)],
                    ));
                    return true;
                }
                self.status = StatusMessage::info(crate::i18n::tr_with(
                    "korean.msg.recovered_from_unreadable_session_store",
                    &[("shown", &shown)],
                ));
                self.notices.push(crate::i18n::tr_with(
                    "korean.msg.the_session_store_could_not_be_read_and",
                    &[("shown", &shown)],
                ));
                return false;
            }
        };
        if persisted.version > PERSIST_VERSION {
            // Written by a newer build: keep an untouched copy before the first overwrite.
            let backup = self
                .store
                .path
                .with_extension(format!("json.v{}.bak", persisted.version));
            if !backup.exists() {
                let _ = fs::copy(&self.store.path, &backup);
            }
            self.status = StatusMessage::info(crate::i18n::tr_with(
                "korean.msg.store_was_written_by_a_newer_lumen_v_bac",
                &[("version", &persisted.version), ("path", &backup.display())],
            ));
        }
        let loaded = self.apply_persisted(persisted);
        if loaded {
            self.seed_store_cache();
        }
        loaded
    }

    /// Fingerprint of the on-disk store used to notice writes by other processes.
    pub(super) fn store_stamp(&self) -> StoreStamp {
        fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
            let meta = fs::metadata(path).ok()?;
            Some((meta.modified().ok()?, meta.len()))
        }
        StoreStamp {
            store: stamp(&self.store.path),
            log: stamp(&self.store.log_path),
        }
    }

    /// Fill the session cache and digest from a freshly loaded store so an unchanged save does
    /// no work and the next changed save can append a patch.
    fn seed_store_cache(&mut self) {
        let list = {
            let mut cache = self.store.sessions_cache.borrow_mut();
            cache.seed(&self.sessions);
            cache.list_fingerprint().unwrap_or(0)
        };
        let rest = serde_json::to_string(&self.store_view::<&[Session]>(&[]));
        if let Ok(rest) = rest {
            self.store
                .saved_digest
                .set(journal::snapshot_digest(&rest, list));
        }
        let snapshot_bytes = fs::metadata(&self.store.path).map_or(0, |meta| meta.len());
        self.store.snapshot_bytes.set(snapshot_bytes);
        let ready = snapshot_bytes > 0
            && journal::read_header(&self.store.log_path)
                .is_some_and(|header| header.base == self.store.saved_digest.get());
        self.store.journal_ready.set(ready);
        self.store.log_checkpoint_due.set(!ready);
        self.store.journal_delta_bytes.set(if ready {
            fs::metadata(&self.store.log_path).map_or(0, |meta| meta.len())
        } else {
            0
        });
    }

    /// Record the in-memory sessions as matching the store on disk.
    pub(super) fn mark_sessions_synced(&mut self, stamp: StoreStamp) {
        let cache = self.store.sessions_cache.borrow();
        let mut synced = HashMap::with_capacity(self.sessions.len());
        for session in &self.sessions {
            // A cold session's messages are not in memory: it counts as synced at the
            // fingerprint it had when it left.
            let fingerprint = cache
                .untouched_spilled_fingerprint(session)
                .or_else(|| cache.fingerprint(&session.id))
                .unwrap_or_else(|| session_fingerprint(session));
            synced.insert(session.id.clone(), fingerprint);
        }
        drop(cache);
        self.store.session_sync.synced = synced;
        self.store.session_sync.stamp = stamp;
    }

    /// Merge sessions written to `sessions.json` by another Lumen process into memory, reading the
    /// store here. Returns true when the in-memory sessions changed. Cheap when nothing was written.
    /// `save` uses this form: it must merge before it overwrites. The desktop poll reads on a worker
    /// instead ([`State::poll_external_sessions`]).
    pub(super) fn ingest_external_sessions(&mut self) -> bool {
        let stamp = self.store_stamp();
        if stamp == self.store.session_sync.stamp {
            return false;
        }
        // Stamp first, read second: a write landing in between is seen on the next call.
        self.store.session_sync.stamp = stamp;
        let Some(persisted) = read_persisted(&self.store.path) else {
            return false;
        };
        self.merge_external_sessions(persisted)
    }

    fn merge_external_sessions(&mut self, persisted: Persisted) -> bool {
        if persisted.sessions.is_empty() {
            // A store without sessions is a reset or a damaged write, never a deletion of all.
            return false;
        }
        let active_id = self.active_session().map(|session| session.id.clone());
        let disk_fps: HashMap<String, u64> = persisted
            .sessions
            .iter()
            .map(|session| (session.id.clone(), session_fingerprint(session)))
            .collect();
        // The merge compares whole transcripts. Keep an untouched cold transcript out of memory
        // when the disk copy is still the one it left at; only a spilled session the merge has to
        // look at (changed on disk, deleted there, or touched locally) is loaded back.
        let mut removed_cold = false;
        let spilled = self.store.sessions_cache.borrow().spilled_ids();
        for id in spilled {
            let Some(index) = self.sessions.iter().position(|session| session.id == id) else {
                self.drop_cold_entry(&id);
                continue;
            };
            let spill_fp = {
                let cache = self.store.sessions_cache.borrow();
                cache.untouched_spilled_fingerprint(&self.sessions[index])
            };
            let synced_fp = self.store.session_sync.synced.get(&id).copied();
            let unchanged = spill_fp
                .filter(|spill_fp| synced_fp == Some(*spill_fp))
                .is_some_and(|spill_fp| disk_fps.get(&id) == Some(&spill_fp));
            if unchanged {
                continue;
            }
            match spill_fp {
                Some(spill_fp) if synced_fp == Some(spill_fp) && !disk_fps.contains_key(&id) => {
                    self.sessions.retain(|session| session.id != id);
                    self.drop_cold_entry(&id);
                    removed_cold = true;
                }
                _ => {
                    self.hydrate_session(&id);
                }
            }
        }
        let changed = merge_sessions(
            &mut self.sessions,
            persisted.sessions,
            &mut self.store.session_sync.synced,
        ) || removed_cold;
        for (id, fingerprint) in disk_fps {
            self.store.session_sync.synced.insert(id, fingerprint);
        }
        self.counter = self.counter.max(persisted.counter);
        if !changed {
            return false;
        }
        let left = active_id.clone().unwrap_or_default();
        if let Some(active_id) = active_id
            && let Some(index) = self.sessions.iter().position(|s| s.id == active_id)
        {
            self.active = index;
        }
        self.active = self.active.min(self.sessions.len().saturating_sub(1));
        self.follow_draft(&left);
        self.sync_open_tabs();
        true
    }

    /// Desktop poll for sessions appended by `lumen ask`, `lumen remote` or another window. A
    /// changed store is read and parsed on a worker and merged here when it lands; true when the
    /// merge changed the sessions.
    pub(super) fn poll_external_sessions(&mut self) -> bool {
        let changed = self.finish_external_read();
        if self
            .store
            .session_sync
            .last_poll
            .is_some_and(|at| self.store.clock.since(at) < EXTERNAL_SESSION_POLL)
        {
            return changed;
        }
        self.store.session_sync.last_poll = Some(self.store.clock.now());
        self.start_external_read();
        changed
    }

    fn start_external_read(&mut self) {
        if self.store.session_sync.read.is_some() {
            return;
        }
        let stamp = self.store_stamp();
        if stamp == self.store.session_sync.stamp {
            return;
        }
        let reader = self.store.session_sync.reader;
        let path = self.store.path.clone();
        self.store.session_sync.read = Some(ExternalRead {
            job: Job::spawn(move || reader(&path)),
            stamp,
            base: self.store.session_sync.stamp,
        });
    }

    fn finish_external_read(&mut self) -> bool {
        let Some(read) = self.store.session_sync.read.as_ref() else {
            return false;
        };
        let persisted = match read.job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(persisted) => persisted,
            JobPoll::Lost => None,
        };
        let Some(read) = self.store.session_sync.read.take() else {
            return false;
        };
        if self.store.session_sync.stamp != read.base {
            // A save (or a synchronous ingest) merged this store, or a newer one, while the worker
            // read: this result is stale and the next poll looks again.
            return false;
        }
        self.store.session_sync.stamp = read.stamp;
        persisted.is_some_and(|persisted| self.merge_external_sessions(persisted))
    }

    fn load_log_fallback(&mut self, corrupt: bool) -> bool {
        let rotated = PathBuf::from(format!("{}.1", self.store.log_path.display()));
        let paths = [self.store.log_path.clone(), rotated];
        // Newest lines first, read backwards: a log of tens of MiB costs what its last
        // checkpoint and the deltas after it cost, and a line past the store cap is skipped
        // without being held.
        let max_line = usize::try_from(MAX_STORE_BYTES).unwrap_or(usize::MAX);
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
                    self.status = StatusMessage::info(crate::i18n::tr(
                        "korean.msg.recovered_from_append_only_session_log",
                    ));
                }
                return true;
            }
        }
        false
    }

    fn restore_ui_prefs(&mut self, persisted: &Persisted) {
        self.theme_dark = persisted.theme_dark;
        self.draft = persisted.draft.clone().into_owned();
        self.cursor = clamp_boundary(&self.draft, persisted.cursor);
        self.sidebar_open = persisted.sidebar_open;
        self.sidebar_width = persisted.sidebar_width.clamp(220.0, 500.0);
        self.inspector_open = persisted.inspector_open;
        self.inspector_width = persisted.inspector_width.clamp(220.0, 480.0);
        self.inspector_wide = persisted.inspector_wide;
        if let Some(tab) = crate::InspectorTab::parse(&persisted.inspector_tab) {
            self.scm.tab = tab;
        }
        self.keys.zoom = if persisted.ui_zoom.is_finite() {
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
        self.chat_only_picked = picked;
        if !picked
            && self.provider == "opengateway"
            && self.providers.find("lumen-native", &self.model).is_some()
        {
            self.provider = "lumen-native".to_owned();
        }
    }

    fn apply_persisted(&mut self, mut persisted: Persisted) -> bool {
        if persisted.sessions.is_empty() {
            return false;
        }
        if let Some(note) = store::migrate(&mut persisted) {
            self.notices.push(note);
        }
        self.restore_ui_prefs(&persisted);
        self.sessions = persisted.sessions;
        self.active = persisted.active.min(self.sessions.len().saturating_sub(1));
        if !persisted.provider.is_empty() && !persisted.model.is_empty() {
            self.provider = persisted.provider.into_owned();
            self.model = persisted.model.into_owned();
        }
        self.adopt_tool_model(persisted.tool_models);
        if let Some(effort) = Effort::parse(&persisted.effort) {
            self.effort = effort;
        }
        self.restore_mode(&persisted.mode);
        self.total_tokens = persisted.total_tokens;
        self.total_cost = persisted.total_cost;
        if !persisted.cwd.is_empty() && Path::new(&*persisted.cwd).is_dir() {
            self.cwd = PathBuf::from(plain_path_text(persisted.cwd.into_owned()));
        }
        self.counter = persisted.counter.max(self.sessions.len() as u64);
        if let Some(mode) = KeepAwakeMode::parse(&persisted.keepawake) {
            self.keepawake_mode = mode;
        }
        self.notifications = persisted.notify;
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
        self.sample_data = persisted.sample_data;
        let mut dock = persisted.dock.into_owned();
        if !dock.is_split() && persisted.split_terminal {
            dock.open_secondary(TabKind::Terminal, &mut primary);
            dock.set_ratio(persisted.split_ratio);
        }
        let area = match &*persisted.focus {
            "Files" => FocusArea::Files,
            "Viewer" => FocusArea::Viewer,
            "Terminal" => FocusArea::Terminal,
            _ => FocusArea::Chat,
        };
        // The persisted tabs, panes and focus are untrusted input: restoring repairs duplicates,
        // dangling panes, unknown sessions and an impossible focus.
        let session_ids: Vec<String> = self.sessions.iter().map(|s| s.id.clone()).collect();
        self.bench = Workbench::restore(primary, dock, area, &session_ids);
        self.drop_destination_tabs();
        self.restore_split_diff(persisted.split_diff);
        self.sync_browser_pane();
        if let Some(mode) = ApprovalMode::parse(&persisted.approval) {
            self.approval_mode = mode;
        }
        self.recent_files = persisted.recent_files.into_owned();
        let recent = persisted.recent_workspaces.into_owned();
        self.recent_workspaces = recent.into_iter().map(plain_path_text).collect();
        self.inbox = persisted.inbox.into_owned();
        let muted = persisted.muted_workspaces.into_owned();
        self.muted_workspaces = muted.into_iter().map(plain_path_text).collect();
        self.workspace_meta = plain_keys(persisted.workspace_meta.into_owned());
        let mut workspace_sessions = plain_keys(persisted.workspace_sessions.into_owned());
        workspace_sessions.remove(&ws_state::key(&self.cwd));
        self.workspace_sessions = workspace_sessions;
        self.workspace_attached = true;
        self.diag.completed = persisted.diag_completed;
        self.vim_mode = persisted.vim_mode;
        self.format_on_save = persisted.format_on_save;
        self.hide_turn_diffs = persisted.hide_turn_diffs;
        self.remote_schemas = persisted.remote_schemas;
        self.draft_dirty = false;
        if !persisted.viewer_path.is_empty() {
            self.tree.viewer_restore_path = persisted.viewer_path.into_owned();
            self.restore_scroll = Some(persisted.viewer_scroll.max(0.0));
        }
        if !persisted.open_buffers.is_empty() {
            let cursor = (persisted.viewer_cursor > 0).then_some(persisted.viewer_cursor);
            let buffers = persisted.open_buffers;
            self.seed_restore_buffers(buffers, cursor);
        }
        // v0 -> v1 migration: assign stable ids + parent links when missing.
        let needs_ids = self.sessions.iter().any(|s| s.id.is_empty());
        if needs_ids || persisted.version == 0 {
            let mut counter = self.counter;
            for session in &mut self.sessions {
                if session.id.is_empty() {
                    counter = counter.saturating_add(1);
                    session.id = format!("s{counter}-{}", session.updated);
                }
            }
            self.counter = counter;
        }
        true
    }

    pub(super) fn ensure_session_ids(&mut self) {
        let mut counter = self.counter;
        let mut kept: HashSet<String> = HashSet::new();
        let mut reserved: HashSet<String> = self
            .sessions
            .iter()
            .filter(|session| !session.id.is_empty())
            .map(|session| session.id.clone())
            .collect();
        for session in &mut self.sessions {
            if !session.id.is_empty() && kept.insert(session.id.clone()) {
                continue;
            }
            loop {
                counter = counter.saturating_add(1);
                let candidate = format!("s{counter}-{}", session.updated);
                if reserved.insert(candidate.clone()) {
                    if !session.id.is_empty() {
                        kept.insert(candidate.clone());
                    }
                    session.id = candidate;
                    break;
                }
            }
        }
        self.counter = counter.max(self.counter);
    }

    /// The sidecar's content: the composer's draft and the drafts of the other sessions.
    fn draft_record(&self) -> serde_json::Value {
        let mut record = serde_json::json!({
            "draft": self.draft, "cursor": self.cursor, "session": self.draft_key(),
        });
        // Newest first, within half of what is read back.
        let mut budget = MAX_DRAFT_BYTES as usize / 2;
        let parked: Vec<serde_json::Value> = self
            .parked_drafts
            .iter()
            .rev()
            .filter(|d| !d.text.is_empty())
            .map_while(|d| {
                budget = budget.checked_sub(d.text.len())?;
                Some(serde_json::json!({
                    "session": d.session, "draft": d.text, "cursor": d.cursor,
                }))
            })
            .collect();
        if !parked.is_empty() {
            record["drafts"] = parked.into();
        }
        record
    }

    /// Persist the unsent draft in its own tiny file so typing never rewrites the transcript.
    pub(super) fn save_draft(&self) {
        // A write the idle autosave started must land first, or it could replace this newer one.
        self.finish_draft_write_blocking();
        let Some(parent) = self.store.path.parent() else {
            return;
        };
        let record = self.draft_record();
        let text = record.to_string();
        let digest = lumen_core::textutil::fnv1a64(text.as_bytes());
        if digest == self.store.saved_draft_digest.get() {
            return;
        }
        if ensure_private_dir(parent).is_err() {
            self.store.save_stats.draft_failed.set(true);
            return;
        }
        let target = parent.join(DRAFT_FILE);
        let written = write_private(&target, &text).is_ok();
        self.store.save_stats.draft_failed.set(!written);
        if written {
            self.store.saved_draft_digest.set(digest);
            self.store
                .save_stats
                .draft_writes
                .set(self.store.save_stats.draft_writes.get() + 1);
        }
    }

    /// The idle autosave: the same write as [`State::save_draft`], on a worker (it ends in an
    /// fsync, which can stall the UI thread for as long as the disk likes). One write at a time;
    /// a draft that changes meanwhile is written by the next autosave. False when it is still
    /// waiting for the write in flight.
    pub(super) fn save_draft_in_background(&mut self) -> bool {
        self.start_draft_write(None)
    }

    /// [`State::save_draft_in_background`]; `done` closes once the write is on disk (or failed,
    /// or there was nothing to write), which is what a store write queued behind it waits for.
    pub(super) fn start_draft_write(&mut self, done: Option<std::sync::mpsc::Sender<()>>) -> bool {
        if self.store.draft_write.borrow().is_some() {
            return false;
        }
        let Some(parent) = self.store.path.parent() else {
            return true;
        };
        let text = self.draft_record().to_string();
        let digest = lumen_core::textutil::fnv1a64(text.as_bytes());
        if digest == self.store.saved_draft_digest.get() {
            return true;
        }
        let parent = parent.to_path_buf();
        let job = Job::spawn(move || {
            let written = ensure_private_dir(&parent).is_ok()
                && write_private(&parent.join(DRAFT_FILE), &text).is_ok();
            drop(done);
            written
        });
        *self.store.draft_write.borrow_mut() = Some((job, digest));
        true
    }

    /// Record a finished background draft write.
    pub(crate) fn poll_draft_write(&self) {
        let state = match self.store.draft_write.borrow().as_ref() {
            Some((job, digest)) => match job.poll() {
                JobPoll::Pending => return,
                JobPoll::Done(written) => Some((written, *digest)),
                JobPoll::Lost => None,
            },
            None => return,
        };
        self.store.draft_write.borrow_mut().take();
        self.store
            .save_stats
            .draft_failed
            .set(!matches!(state, Some((true, _))));
        if let Some((true, digest)) = state {
            self.store.saved_draft_digest.set(digest);
            let writes = &self.store.save_stats.draft_writes;
            writes.set(writes.get() + 1);
        }
    }

    /// Wait (bounded) for the background draft write, then record it.
    pub(super) fn finish_draft_write_blocking(&self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let state = match self.store.draft_write.borrow().as_ref() {
                None => return,
                Some((job, digest)) => match job.poll() {
                    JobPoll::Pending => None,
                    JobPoll::Done(written) => Some((written, *digest)),
                    JobPoll::Lost => Some((false, *digest)),
                },
            };
            match state {
                Some((written, digest)) => {
                    self.store.draft_write.borrow_mut().take();
                    if written {
                        self.store.saved_draft_digest.set(digest);
                        let writes = &self.store.save_stats.draft_writes;
                        writes.set(writes.get() + 1);
                    }
                    return;
                }
                None if Instant::now() >= deadline => {
                    self.store.draft_write.borrow_mut().take();
                    return;
                }
                None => std::thread::sleep(Duration::from_millis(1)),
            }
        }
    }

    pub(super) fn load_draft_sidecar(&mut self) {
        let Some(parent) = self.store.path.parent() else {
            return;
        };
        let Ok(text) = read_capped_at(&parent.join(DRAFT_FILE), MAX_DRAFT_BYTES) else {
            return;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            return;
        };
        let record = |value: &serde_json::Value| {
            let draft = value.get("draft")?.as_str()?.to_owned();
            let cursor = value
                .get("cursor")
                .and_then(serde_json::Value::as_u64)
                .map_or(0, |cursor| cursor as usize);
            let session = value
                .get("session")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            Some((session, draft, cursor))
        };
        let Some(top) = record(&value) else {
            return;
        };
        // A sidecar written before drafts were per session names none: it is the active one's.
        let active = self.draft_key();
        let others = value
            .get("drafts")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .rev()
            .filter_map(record);
        for (session, draft, cursor) in others.chain([top]) {
            let session = session.unwrap_or_else(|| active.clone());
            if session == active {
                self.cursor = clamp_boundary(&draft, cursor);
                self.draft = draft;
            } else {
                self.park_draft(crate::draft::ParkedDraft {
                    session,
                    text: draft,
                    cursor,
                    images: Vec::new(),
                });
            }
        }
        self.store
            .saved_draft_digest
            .set(lumen_core::textutil::fnv1a64(text.as_bytes()));
    }
}

impl Drop for State {
    /// A normal exit disconnects a live debug session and writes what the debounce was still
    /// holding back.
    fn drop(&mut self) {
        self.interrupt_turn_for_exit();
        self.stop_dap_and_wait();
        self.flush_saves();
        self.backup_unsaved_buffers();
        if !self.store.session_only_writer {
            // Lands a background draft write and writes a draft typed after the last autosave.
            self.save_draft();
        }
        self.remove_spill_dir();
    }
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
    pub(crate) path: PathBuf,
    pub(crate) log_path: PathBuf,
    pub(crate) saved_digest: Cell<u64>,
    pub(crate) saved_companion_digest: Cell<u64>,
    /// This window's share of the phone snapshot.
    companion: Arc<companion::CompanionShare>,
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
            companion: Arc::new(companion::CompanionShare::new(data_dir)),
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
}
