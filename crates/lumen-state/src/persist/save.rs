//! The save pipeline: debounce, store write under the lock, companion mirror, delta log.

use std::borrow::Cow;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_core::fsutil::{ensure_private_dir, write_private};
use lumen_core::tabs::TabKind;
use lumen_core::timeutil::now_secs;

use crate::INBOX_TAB;
use crate::SETTINGS_TAB;
use crate::State;
use crate::model::Session;
use crate::types::FocusArea;

use self::log::{CheckpointView, DeltaLineView, DeltaView};
use self::store::{PERSIST_VERSION, Store, overlay_sessions_on_store};
use self::stream::{Blob, MainPayload, Splice};
use super::writer::{self, SaveStatus};
use super::*;
use crate::status::{StatusKind, StatusMessage};

/// Longest the exit path waits for a write already in flight.
const EXIT_WAIT: Duration = Duration::from_secs(5);
/// First retry delay after a failed store save.
const SAVE_BACKOFF_MIN: Duration = Duration::from_secs(1);
/// Longest retry delay after repeated store save failures.
const SAVE_BACKOFF_MAX: Duration = Duration::from_secs(30);

impl State {
    /// Ask for the state to be persisted.
    ///
    /// With a debounce (the desktop app) the write is deferred to the next tick after
    /// [`SAVE_DEBOUNCE`] and any further requests in the window ride along; without one
    /// (headless commands, tests) it happens now.
    pub(crate) fn save(&mut self) {
        self.store
            .save_stats
            .requests
            .set(self.store.save_stats.requests.get() + 1);
        if self.store.save_debounce.is_zero() {
            self.save_now();
        } else if self.store.save_requested.is_none() {
            self.store.save_requested = Some(self.store.clock.now());
        }
    }

    /// True while a requested save has not been written yet.
    #[cfg(test)]
    pub(crate) fn save_pending(&self) -> bool {
        self.store.save_requested.is_some()
    }

    /// True while the save worker has a write in flight that only a poll notices finishing.
    pub(crate) fn save_worker_pending(&self) -> bool {
        self.store
            .writer
            .as_ref()
            .is_some_and(|writer| writer.in_flight)
    }

    /// Write a pending save once its debounce window has passed. Called from `tick`.
    pub(crate) fn flush_due_save(&mut self) {
        if self.store.save_requested.is_some_and(|since| {
            self.store.clock.since(since) >= self.store.save_debounce.max(self.store.save_backoff)
        }) {
            self.save_now();
        }
    }

    /// Request a save when the tabs, panes or focus changed since the last request, whoever
    /// changed them: a path that moves a tab without calling `save` still persists the layout.
    pub(crate) fn save_if_workbench_changed(&mut self) {
        if self.bench != self.store.bench_seen {
            self.store.bench_seen = self.bench.clone();
            self.save();
        }
    }

    /// Write any pending save immediately (exit, tests).
    pub(crate) fn flush_saves(&mut self) {
        self.save_if_workbench_changed();
        // A write in flight finishes first (bounded), then whatever is still pending is written
        // here, synchronously: the process is about to exit.
        if let Some(done) = self
            .store
            .writer
            .as_mut()
            .and_then(|writer| writer.wait(EXIT_WAIT))
        {
            self.finish_write(done);
        }
        if self.store.save_requested.is_some() {
            self.save_now_blocking();
        }
    }

    /// Persist state now. Safe against other Lumen processes sharing the data dir: the write
    /// happens under an advisory lock after merging sessions another process stored.
    pub(crate) fn save_now(&mut self) {
        if self.store.save_debounce.is_zero() {
            self.save_now_blocking();
        } else {
            self.save_async();
        }
    }

    /// The desktop save: never waits for the store lock or the disk on the calling thread. A busy
    /// lock is retried on later ticks; the write itself runs on the writer thread.
    fn save_async(&mut self) {
        if self
            .store
            .writer
            .as_ref()
            .is_some_and(|writer| writer.in_flight)
        {
            return; // coalesced: the request stays pending until the write in flight is done
        }
        let Some(parent) = self.store.path.parent().map(Path::to_path_buf) else {
            return;
        };
        if ensure_private_dir(&parent).is_err() {
            self.store.save_requested = None;
            self.store.save_status = SaveStatus::Failed("the data folder is not writable".into());
            return;
        }
        let now = self.store.clock.now();
        let lock =
            lumen_core::fsutil::FileLock::acquire(&parent.join(STORE_LOCK_FILE), Duration::ZERO);
        if lock.is_none() {
            let since = *self.store.lock_wait_since.get_or_insert(now);
            if self.store.clock.since(since) < STORE_LOCK_TIMEOUT {
                // Another Lumen holds the store: look again soon instead of waiting here.
                self.store.save_requested = Some(now);
                self.store.save_status = SaveStatus::Waiting;
                return;
            }
            // Held for too long: write anyway (the stamp check still guards the merge).
        }
        self.store.lock_wait_since = None;
        self.store.save_requested = None;
        self.save_locked(&parent, lock, true);
    }

    /// Land what the writer finished: digests and stats on success, a visible failure (with a
    /// retry) otherwise, a merge request when another process wrote first.
    pub(crate) fn poll_save_worker(&mut self) -> bool {
        let Some(done) = self
            .store
            .writer
            .as_mut()
            .and_then(writer::SaveWorker::poll)
        else {
            return false;
        };
        self.finish_write(done);
        true
    }

    fn finish_write(&mut self, done: writer::WriteDone) {
        use writer::WriteDone::{Failed, Stale, Written};
        match done {
            Written { main, companion } => {
                if let Some((digest, bytes)) = main {
                    self.store.saved_digest.set(digest);
                    let stats = &self.store.save_stats;
                    stats.main_writes.set(stats.main_writes.get() + 1);
                    stats.main_bytes.set(stats.main_bytes.get() + bytes);
                    let stamp = self.store_stamp();
                    self.mark_sessions_synced(stamp);
                }
                if let Some(digest) = companion {
                    self.store.saved_companion_digest.set(digest);
                }
                self.store.save_backoff = Duration::ZERO;
                if self.status.kind() == StatusKind::SaveFailed {
                    self.status = StatusMessage::success("Saved");
                }
                self.store.save_status = SaveStatus::Idle;
            }
            Stale => {
                // Another process wrote the store since our last merge: read it (off thread),
                // merge, and save again afterwards.
                self.store.save_status = SaveStatus::Saving;
                self.store.save_requested = Some(self.store.clock.now());
                self.start_external_read();
            }
            Failed(reason) => {
                self.store.save_backoff =
                    (self.store.save_backoff * 2).clamp(SAVE_BACKOFF_MIN, SAVE_BACKOFF_MAX);
                self.store.save_requested = Some(self.store.clock.now());
                self.status = StatusMessage::save_failed(format!("Could not save: {reason}"));
                self.store.save_status = SaveStatus::Failed(reason);
            }
        }
    }

    /// What persistence is doing: idle, waiting for another Lumen, writing, or failing.
    pub fn save_status(&self) -> &SaveStatus {
        &self.store.save_status
    }

    pub(crate) fn save_now_blocking(&mut self) {
        self.store.save_requested = None;
        let Some(parent) = self.store.path.parent().map(Path::to_path_buf) else {
            return;
        };
        if ensure_private_dir(&parent).is_err() {
            return;
        }
        // Best effort: after the timeout the merge below still runs, only unserialized.
        let store_lock = lumen_core::fsutil::FileLock::acquire(
            &parent.join(STORE_LOCK_FILE),
            STORE_LOCK_TIMEOUT,
        );
        self.ingest_external_sessions();
        self.save_locked(&parent, store_lock, false);
    }

    /// The persisted view of `self`, borrowing everything it can.
    pub(crate) fn store_view<'a, S>(&'a self, sessions: S) -> Store<'a, S> {
        let focus = match self.focus() {
            FocusArea::Chat => "Chat",
            FocusArea::Files => "Files",
            FocusArea::Viewer => "Viewer",
            FocusArea::Terminal => "Terminal",
        };
        let viewer_path = self
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.as_str())
            .filter(|path| !path.starts_with("git diff") && !path.starts_with("git status"))
            .unwrap_or_default();
        let open_buffers = self.open_buffer_records();
        let viewer_cursor = self.editor.as_ref().map_or(0, |editor| editor.cursor);
        Store {
            version: PERSIST_VERSION,
            sessions,
            active: self.active,
            provider: Cow::Borrowed(&self.provider),
            model: Cow::Borrowed(&self.model),
            effort: Cow::Borrowed(self.effort.as_str()),
            mode: Cow::Borrowed(self.mode.as_str()),
            total_tokens: self.total_tokens,
            total_cost: self.total_cost,
            cwd: self.cwd.to_string_lossy(),
            counter: self.counter,
            keepawake: Cow::Borrowed(self.keepawake_mode.label()),
            notify: self.notifications,
            tabs: Some(Cow::Borrowed(self.tabs())),
            theme_dark: self.theme_dark,
            open_tabs: self
                .tabs()
                .tabs
                .iter()
                .filter_map(|tab| match tab {
                    TabKind::Session(id) => Some(id.clone()),
                    TabKind::Settings => Some(SETTINGS_TAB.to_owned()),
                    TabKind::Inbox => Some(INBOX_TAB.to_owned()),
                    TabKind::Terminal => None,
                    TabKind::Tasks => Some(crate::TASKS_TAB.to_owned()),
                    TabKind::PullRequest => Some(crate::PULL_REQUEST_TAB.to_owned()),
                })
                .collect(),
            sample_data: self.sample_data,
            // The draft lives in `DRAFT_FILE`; keeping it out of here makes typing free.
            draft: Cow::Borrowed(""),
            cursor: 0,
            sidebar_open: self.sidebar_open,
            sidebar_width: self.sidebar_width,
            inspector_open: self.inspector_open,
            inspector_width: self.inspector_width,
            inspector_wide: self.inspector_wide,
            inspector_tab: Cow::Borrowed(self.scm.tab.key()),
            ui_zoom: self.keys.zoom,
            split_terminal: self.dock().is_split(),
            split_ratio: self.dock().root_ratio(),
            dock: Cow::Borrowed(self.dock()),
            approval: Cow::Borrowed(self.approval_mode.label()),
            focus: Cow::Borrowed(focus),
            viewer_path: Cow::Borrowed(viewer_path),
            viewer_scroll: self.viewer_scroll,
            open_buffers,
            viewer_cursor,
            recent_files: Cow::Borrowed(&self.recent_files),
            recent_workspaces: Cow::Borrowed(&self.recent_workspaces),
            inbox: Cow::Borrowed(&self.inbox),
            muted_workspaces: Cow::Borrowed(&self.muted_workspaces),
            workspace_meta: Cow::Borrowed(&self.workspace_meta),
            diag_completed: self.diag.completed,
            vim_mode: self.vim_mode,
            format_on_save: self.format_on_save,
        }
    }

    pub(super) fn save_locked(
        &mut self,
        parent: &Path,
        lock: Option<lumen_core::fsutil::FileLock>,
        asynchronous: bool,
    ) {
        let mut job = writer::WriteJob {
            store: self.store.path.clone(),
            main: None,
            companion: None,
            expect: self.store.session_sync.stamp,
            lock,
        };
        self.store
            .save_stats
            .calls
            .set(self.store.save_stats.calls.get() + 1);
        if !self.store.session_only_writer {
            self.save_draft();
        }
        self.reconcile_cold();
        let refreshed = self
            .store
            .sessions_cache
            .borrow_mut()
            .refresh(&self.sessions);
        let Some((fingerprint, encoded)) = refreshed else {
            self.store.save_status = SaveStatus::Failed(
                "a transcript could not be encoded or read back; the store was not changed".into(),
            );
            return;
        };
        self.store
            .save_stats
            .session_serializations
            .set(self.store.save_stats.session_serializations.get() + encoded);
        let blobs = self.store.sessions_cache.borrow().blobs(&self.sessions);
        let Some(blobs) = blobs else {
            self.store.save_status = SaveStatus::Failed(
                "a transcript could not be encoded or read back; the store was not changed".into(),
            );
            return;
        };
        let wrote_main = {
            let cache = self.store.sessions_cache.borrow();
            // Everything but the transcript, plus the transcript fingerprint, decides
            // whether the store changed.
            let rest = serde_json::to_string(&self.store_view::<&[Session]>(&[])).ok();
            let digest = rest.as_ref().map(|text| {
                lumen_core::textutil::fnv1a64(text.as_bytes())
                    ^ fingerprint.wrapping_mul(0x9e37_79b9_7f4a_7c15)
            });
            let snapshot_changed =
                digest.is_some_and(|digest| digest != self.store.saved_digest.get());
            let wrote_main = match digest {
                Some(digest) if snapshot_changed && asynchronous => {
                    job.main = self.encode_main(blobs.clone()).map(|text| (text, digest));
                    false
                }
                Some(digest) if snapshot_changed => self.write_main(&blobs, digest),
                _ => false,
            };
            if !self.store.session_only_writer {
                if asynchronous {
                    job.companion = self.encode_companion(parent);
                } else {
                    self.write_companion(parent);
                }
            }
            if snapshot_changed && fingerprint != self.store.last_log_fingerprint.get() {
                self.append_log(&cache, &blobs, fingerprint);
            }
            wrote_main
        };
        if wrote_main {
            let stamp = self.store_stamp();
            self.mark_sessions_synced(stamp);
        }
        if asynchronous && (job.main.is_some() || job.companion.is_some()) {
            let writer = self
                .store
                .writer
                .get_or_insert_with(writer::SaveWorker::spawn);
            if writer.submit(job) {
                self.store.save_status = SaveStatus::Saving;
            } else {
                self.store.writer = None;
                self.store.save_status = SaveStatus::Failed("the save worker stopped".into());
            }
        }
    }

    /// `sessions.json` without its transcripts: the settings part of the store as the head and
    /// tail of a [`Splice`] (None when it cannot be encoded).
    fn main_splice(&self) -> Option<Splice> {
        let text = serde_json::to_string_pretty(&self.store_view::<&[Session]>(&[])).ok()?;
        let prefix = format!("{{\n  \"version\": {PERSIST_VERSION},\n  \"sessions\": ");
        Splice::cut(&text, &prefix)
    }

    /// What `sessions.json` becomes. A normal save streams the transcripts from `blobs`; the
    /// headless writer overlays its sessions on the settings of the store on disk (read without
    /// its sessions) and streams the same way.
    fn encode_main(&self, blobs: Vec<Blob>) -> Option<MainPayload> {
        let mut splice = self.main_splice()?;
        if self.store.session_only_writer
            && let Some(overlaid) = overlay_sessions_on_store(&self.store.path, &splice)
        {
            splice = overlaid;
        }
        Some(MainPayload::Stream { splice, blobs })
    }

    /// `companion-state.json` when it changed: (path, text, digest).
    fn encode_companion(&self, parent: &Path) -> Option<(PathBuf, String, u64)> {
        let json = self.companion_json()?;
        let digest = lumen_core::textutil::fnv1a64(json.as_bytes());
        (digest != self.store.saved_companion_digest.get()).then(|| {
            (
                parent.join(lumen_core::paths::COMPANION_STATE_FILE),
                json,
                digest,
            )
        })
    }

    /// Rewrite `sessions.json`; true when it was written.
    pub(super) fn write_main(&self, blobs: &[Blob], digest: u64) -> bool {
        let Some(payload) = self.encode_main(blobs.to_vec()) else {
            return false;
        };
        let Ok(bytes) = payload.write_private(&self.store.path) else {
            return false;
        };
        self.store.saved_digest.set(digest);
        let stats = &self.store.save_stats;
        stats.main_writes.set(stats.main_writes.get() + 1);
        stats.main_bytes.set(stats.main_bytes.get() + bytes);
        true
    }

    /// `companion-state.json`: what the PWA and remote clients poll.
    fn companion_json(&self) -> Option<String> {
        let approvals = self
            .pending_approvals()
            .into_iter()
            .map(|item| {
                serde_json::json!({
                    "id": item.id,
                    "tool": item.tool,
                    "detail": item.detail,
                })
            })
            .collect::<Vec<_>>();
        let companion = serde_json::json!({
            "workspace": self.cwd.to_string_lossy(),
            "status": if self.busy() { "working" } else { "idle" },
            "detail": self.status.text(),
            "sessions": self.sessions.iter().enumerate().map(|(index, session)| serde_json::json!({
                "id": session.id,
                "title": session.title,
                "unread": session.unread,
                "active": index == self.active_index(),
                "updated": session.updated,
                "messages": session.messages.len(),
            })).collect::<Vec<_>>(),
            "approvals": approvals,
        });
        serde_json::to_string_pretty(&companion).ok()
    }

    pub(super) fn write_companion(&self, parent: &Path) {
        if let Some((target, json, digest)) = self.encode_companion(parent)
            && write_private(&target, &json).is_ok()
        {
            self.store.saved_companion_digest.set(digest);
        }
    }

    /// Append a recovery record: a full checkpoint when the log is new, rotated or unseen by
    /// this process, otherwise only the sessions that changed since the previous record.
    /// Large records are rate limited; a skipped record's changes ride in the next one.
    /// The record is streamed into the file (see `stream.rs`), never built as one string.
    pub(super) fn append_log(&self, cache: &SessionsCache, blobs: &[Blob], fingerprint: u64) {
        let size_before = fs::metadata(&self.store.log_path)
            .ok()
            .map(|meta| meta.len());
        let checkpoint = self.store.log_checkpoint_due.get() || size_before.is_none();
        let mut synced = self.store.log_synced.borrow_mut();
        // A cold session is copied from its spill file, which only happens when the log has not
        // seen its current text (normally never: it is evicted only after a record).
        let upsert: Vec<Blob> = if checkpoint {
            Vec::new()
        } else {
            self.sessions
                .iter()
                .filter_map(|session| {
                    let (fp, blob) = cache.blob(&session.id)?;
                    (synced.get(&session.id) != Some(&fp)).then_some(blob)
                })
                .collect()
        };
        let carried: &[Blob] = if checkpoint { blobs } else { &upsert };
        let estimate: usize = carried.iter().map(Blob::len).sum();
        let due = estimate < LOG_THROTTLE_BYTES
            || self
                .store
                .last_log_append
                .get()
                .is_none_or(|at| at.elapsed() >= LOG_MIN_INTERVAL);
        if !due {
            return;
        }
        let ts = now_secs();
        let record = if checkpoint {
            let snapshot = self.store_view::<&[Session]>(&[]);
            serde_json::to_string(&CheckpointView {
                version: PERSIST_VERSION,
                ts,
                snapshot: &snapshot,
            })
            .map(|text| {
                let prefix = format!(
                    "{{\"version\":{PERSIST_VERSION},\"ts\":{ts},\"snapshot\":{{\"version\":{PERSIST_VERSION},\"sessions\":"
                );
                (text, prefix)
            })
        } else {
            let rest = self.store_view::<&[Session]>(&[]);
            serde_json::to_string(&DeltaLineView {
                version: PERSIST_VERSION,
                ts,
                delta: DeltaView {
                    upsert: Vec::new(),
                    order: self.sessions.iter().map(|s| s.id.as_str()).collect(),
                    rest: &rest,
                },
            })
            .map(|text| {
                let prefix =
                    format!("{{\"version\":{PERSIST_VERSION},\"ts\":{ts},\"delta\":{{\"upsert\":");
                (text, prefix)
            })
        };
        let Ok((text, prefix)) = record else {
            return;
        };
        let Some(splice) = Splice::cut(&text, &prefix) else {
            return;
        };
        drop(text);
        let mut options = fs::OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let Ok(file) = options.open(&self.store.log_path) else {
            return;
        };
        let mut out = BufWriter::with_capacity(256 * 1024, file);
        let written = splice
            .write_to(&mut out, carried)
            .and_then(|bytes| out.write_all(b"\n").map(|()| bytes + 1))
            .and_then(|bytes| out.flush().map(|()| bytes));
        let Ok(line_len) = written else {
            // A torn record is skipped on recovery; end its line so the next one stays whole.
            let _ = out.get_mut().write_all(b"\n");
            return;
        };
        let stats = &self.store.save_stats;
        stats.log_appends.set(stats.log_appends.get() + 1);
        stats.log_bytes.set(stats.log_bytes.get() + line_len);
        self.store.last_log_append.set(Some(Instant::now()));
        self.store.last_log_fingerprint.set(fingerprint);
        synced.clear();
        synced.extend(self.sessions.iter().filter_map(|session| {
            cache
                .fingerprint(&session.id)
                .map(|fp| (session.id.clone(), fp))
        }));
        if checkpoint {
            self.store.log_checkpoint_due.set(false);
            self.store.log_checkpoint_bytes.set(line_len);
        }
        let size = size_before.unwrap_or(0) + line_len;
        // Rotating re-checkpoints the whole store, so let the deltas grow by at least one
        // store's worth first: checkpoints then cost at most as much as the deltas they trim.
        let checkpoint_bytes = self.store.log_checkpoint_bytes.get();
        if size > checkpoint_bytes + checkpoint_bytes.max(LOG_ROTATE_BYTES) {
            let rotated = self.store.log_path.with_extension("log.jsonl.1");
            if fs::rename(&self.store.log_path, rotated).is_ok() {
                self.store.log_checkpoint_due.set(true);
            }
        }
    }
}
