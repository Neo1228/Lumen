//! The save pipeline: debounce, store write under the lock, companion mirror, delta log.

use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lumen_core::fsutil::ensure_private_dir;
use lumen_core::tabs::TabKind;

use crate::INBOX_TAB;
use crate::SETTINGS_TAB;
use crate::State;
use crate::model::Session;
use crate::types::FocusArea;

use self::store::{PERSIST_VERSION, Store};
use super::writer::{self, SaveStatus};
use super::*;
use crate::status::{StatusKind, StatusMessage};
use lumen_companion::snapshot_share::{self, CompanionShare};
use lumen_store::stream::{Blob, MainPayload, Splice};

/// Snapshot sizes at or below this keep rewriting `sessions.json` on every save (small and cheap).
const SMALL_COMPACT_BYTES: u64 = 512 * 1024;

/// Delta bytes since the last snapshot before a large store compacts its journal.
const COMPACT_DELTA_BYTES: u64 = LOG_ROTATE_BYTES;

/// Longest the exit path waits for a write already in flight.
const EXIT_WAIT: Duration = Duration::from_secs(5);
/// First retry delay after a failed store save.
const SAVE_BACKOFF_MIN: Duration = Duration::from_secs(1);
/// Longest retry delay after repeated store save failures.
const SAVE_BACKOFF_MAX: Duration = Duration::from_secs(30);

impl State {
    /// The deleted chats `ids` can no longer come back: take their text out of the journal, the
    /// one before it and every copy of the store, not only out of the next snapshot.
    pub(crate) fn purge_from_disk(&mut self, ids: impl Iterator<Item = String>) {
        self.store.purge_requested.extend(ids);
        self.save();
    }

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
        // Nothing is written, so nothing may stay pending for a tick to wait on.
        if self.store.unsaved() {
            return;
        }
        self.mark_new_install();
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
        if self.layout.bench != self.store.bench_seen {
            self.store.bench_seen = self.layout.bench.clone();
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
        self.finish_draft_write_blocking();
    }

    /// Persist state now. Safe against other Lumen processes sharing the data dir: the write
    /// happens under an advisory lock after merging sessions another process stored.
    pub(crate) fn save_now(&mut self) {
        if self.store.unsaved() {
            return;
        }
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
            // Coalesced: the request stays pending until the write in flight is done.
            let now = self.store.clock.now();
            self.store.save_requested.get_or_insert(now);
            return;
        }
        // One draft write at a time too, so an older draft can never land after a newer one.
        self.poll_draft_write();
        if self.store.draft_write.borrow().is_some() {
            let now = self.store.clock.now();
            self.store.save_requested.get_or_insert(now);
            return;
        }
        let Some(parent) = self.store.path.parent().map(Path::to_path_buf) else {
            return;
        };
        if ensure_private_dir(&parent).is_err() {
            self.store.save_requested = None;
            self.store.save_status =
                SaveStatus::Failed(lumen_i18n::tr("korean.msg.the_data_folder_is_not_writable"));
            return;
        }
        let now = self.store.clock.now();
        let lock_path = parent.join(STORE_LOCK_FILE);
        let lock = lumen_core::fsutil::FileLock::acquire(&lock_path, Duration::ZERO);
        if lock.is_none() {
            // A lock file that cannot even be opened is a read-only folder, not another Lumen.
            let openable = fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(&lock_path);
            if openable.is_err() {
                self.store.save_requested = None;
                self.store.save_status = SaveStatus::Failed(lumen_i18n::tr(
                    "korean.msg.the_data_folder_is_not_writable",
                ));
                return;
            }
            let since = *self.store.lock_wait_since.get_or_insert(now);
            if self.store.clock.since(since) < self.store.lock_timeout {
                // Another Lumen holds the store: look again soon instead of waiting here.
                self.store.save_requested = Some(now);
                self.store.save_status = SaveStatus::Waiting;
                return;
            }
            // Held for too long: write anyway (the stamp check still guards the merge).
        }
        self.store.lock_wait_since = None;
        self.store.save_requested = None;
        self.save_locked(lock, true);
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
        if !matches!(done, Written { .. }) {
            let unfinished = std::mem::take(&mut self.store.purge_in_flight);
            self.store.purge_requested.extend(unfinished);
        }
        if !matches!(done, Written { .. }) {
            self.store.session_sync.writing_shared = None;
        }
        match done {
            Written {
                main,
                companion,
                journal,
            } => {
                let mut wrote = false;
                if let Some((digest, bytes)) = main {
                    self.store.saved_digest.set(digest);
                    self.store.snapshot_bytes.set(bytes);
                    let stats = &self.store.save_stats;
                    stats.main_writes.set(stats.main_writes.get() + 1);
                    stats.main_bytes.set(stats.main_bytes.get() + bytes);
                    self.store
                        .sessions_cache
                        .borrow_mut()
                        .release(KEEP_BLOB_BYTES);
                    wrote = true;
                }
                if journal.compacted.is_some() {
                    self.store.purge_in_flight.clear();
                }
                if let Some(bytes) = journal.compacted {
                    self.store.journal_delta_bytes.set(journal.carried);
                    self.store.journal_ready.set(true);
                    self.store.log_checkpoint_due.set(false);
                    let stats = &self.store.save_stats;
                    stats.log_bytes.set(stats.log_bytes.get() + bytes);
                    stats.log_appends.set(stats.log_appends.get() + 1);
                    self.store.last_log_append.set(Some(Instant::now()));
                    wrote = true;
                } else if let Some(bytes) = journal.appended {
                    let total = self.store.journal_delta_bytes.get() + bytes;
                    self.store.journal_delta_bytes.set(total);
                    self.store.journal_ready.set(true);
                    let stats = &self.store.save_stats;
                    stats.log_bytes.set(stats.log_bytes.get() + bytes);
                    stats.log_appends.set(stats.log_appends.get() + 1);
                    self.store.last_log_append.set(Some(Instant::now()));
                    wrote = true;
                }
                if let Some(bytes) = journal.appended
                    && journal.compacted.is_some()
                {
                    let stats = &self.store.save_stats;
                    stats.log_bytes.set(stats.log_bytes.get() + bytes);
                }
                if let Some(digest) = companion {
                    self.store.saved_companion_digest.set(digest);
                }
                if wrote {
                    let stamp = self.store_stamp();
                    self.mark_sessions_synced(stamp);
                    if let Some(written) = self.store.session_sync.writing_shared.take() {
                        self.store.session_sync.shared = written;
                    }
                }
                self.store.save_backoff = Duration::ZERO;
                if self.status.kind() == StatusKind::SaveFailed {
                    self.status = StatusMessage::success("Saved");
                }
                self.store.save_status = SaveStatus::Idle;
            }
            Stale => {
                // Another process wrote the store since our last merge: read it (off thread),
                // merge, and save again afterwards. Our cached changes are relative to the old
                // snapshot, so drop them and rebuild from the merged state.
                self.store.sessions_cache.borrow_mut().clear();
                self.store.save_status = SaveStatus::Saving;
                self.store.save_requested = Some(self.store.clock.now());
                self.start_external_read();
            }
            Failed(reason) => {
                // The disk copy is still the older snapshot: forget cached changes so the retry
                // encodes the whole difference against it.
                self.forget_cached_changes();
                self.store.save_backoff =
                    (self.store.save_backoff * 2).clamp(SAVE_BACKOFF_MIN, SAVE_BACKOFF_MAX);
                self.store.save_requested = Some(self.store.clock.now());
                self.status = StatusMessage::save_failed(lumen_i18n::tr_with(
                    "korean.msg.could_not_save",
                    &[("reason", &reason)],
                ));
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
        if self.store.unsaved() {
            return;
        }
        let Some(parent) = self.store.path.parent().map(Path::to_path_buf) else {
            return;
        };
        if ensure_private_dir(&parent).is_err() {
            return;
        }
        // Best effort: after the timeout the merge below still runs, only unserialized.
        let store_lock = lumen_core::fsutil::FileLock::acquire(
            &parent.join(STORE_LOCK_FILE),
            self.store.lock_timeout,
        );
        self.ingest_external_sessions();
        self.save_locked(store_lock, false);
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
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.path.as_str())
            .filter(|path| !path.starts_with("git diff") && !path.starts_with("git status"))
            .unwrap_or_default();
        let open_buffers = self.open_buffer_records();
        let viewer_cursor = self.code.editor.as_ref().map_or(0, |editor| editor.cursor);
        Store {
            version: PERSIST_VERSION,
            sessions,
            active: self.chats.active,
            provider: Cow::Borrowed(&self.models.provider),
            model: Cow::Borrowed(&self.models.model),
            effort: Cow::Borrowed(self.models.effort.as_str()),
            mode: Cow::Borrowed(self.models.mode.as_str()),
            total_tokens: self.chats.total_tokens,
            total_cost: self.chats.total_cost,
            cwd: self.ws.cwd.to_string_lossy(),
            counter: self.chats.serial(),
            keepawake: Cow::Borrowed(self.attention.keepawake_mode.label()),
            notify: self.attention.notifications,
            tabs: Some(Cow::Borrowed(self.tabs())),
            theme_dark: self.app.theme_dark,
            open_tabs: self
                .tabs()
                .tabs
                .iter()
                .filter_map(|tab| match tab {
                    TabKind::Session(id) => Some(id.clone()),
                    TabKind::Settings => Some(SETTINGS_TAB.to_owned()),
                    TabKind::Inbox => Some(INBOX_TAB.to_owned()),
                    TabKind::Terminal | TabKind::Diff | TabKind::Browser | TabKind::Editor(_) => {
                        None
                    }
                    TabKind::Tasks => Some(crate::TASKS_TAB.to_owned()),
                    TabKind::PullRequest => Some(crate::PULL_REQUEST_TAB.to_owned()),
                })
                .collect(),
            sample_data: self.host.sample_data,
            // The draft lives in `DRAFT_FILE`; keeping it out of here makes typing free.
            draft: Cow::Borrowed(""),
            cursor: 0,
            sidebar_open: self.layout.sidebar_open,
            sidebar_width: self.layout.sidebar_width,
            inspector_open: self.layout.inspector_open,
            inspector_width: self.layout.inspector_width,
            inspector_wide: self.layout.inspector_wide,
            inspector_tab: Cow::Borrowed(self.scm.tab.key()),
            ui_zoom: self.app.keys.zoom,
            dock: Cow::Borrowed(self.dock()),
            split_diff: self.split_diff_record(),
            split_editor: self.split_editor_record(),
            approval: Cow::Borrowed(self.chat.approval_mode.label()),
            focus: Cow::Borrowed(focus),
            viewer_path: Cow::Borrowed(viewer_path),
            viewer_scroll: self.preview.viewer_scroll,
            open_buffers,
            viewer_cursor,
            recent_files: Cow::Borrowed(&self.ws.recent_files),
            recent_workspaces: Cow::Borrowed(&self.ws.recent_workspaces),
            inbox: Cow::Borrowed(&self.attention.inbox),
            muted_workspaces: Cow::Borrowed(self.attention.muted_workspaces()),
            workspace_meta: Cow::Borrowed(&self.ws.workspace_meta),
            workspace_sessions: ws_state::map_without_active(
                &self.ws.workspace_sessions,
                &self.ws.cwd,
            ),
            diag_completed: self.code.diag.completed,
            vim_mode: self.code.vim_mode,
            format_on_save: self.code.format_on_save,
            hide_turn_diffs: self.transcript.hide_turn_diffs,
            remote_schemas: self.code.remote_schemas,
            tool_models: self.models.chat_only_picked && self.models.provider == "opengateway",
            extra: Cow::Borrowed(&self.store.extra),
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one save pipeline: change detection, delta build, compaction decision and handoff"
    )]
    pub(super) fn save_locked(
        &mut self,
        lock: Option<lumen_core::fsutil::FileLock>,
        asynchronous: bool,
    ) {
        let mut job = writer::WriteJob {
            store: self.store.path.clone(),
            log: self.store.log_path.clone(),
            main: None,
            companion: None,
            delta: None,
            compact: None,
            base_digest: self.store.saved_digest.get(),
            expect: self.store.session_sync.stamp,
            lock,
            after: None,
        };
        self.store
            .save_stats
            .calls
            .set(self.store.save_stats.calls.get() + 1);
        if !self.store.session_only_writer {
            if asynchronous {
                // The fsync runs off this thread, and the store write still waits for it: text
                // that moved from the transcript into the composer is durable before the
                // transcript without it is.
                // Unbounded: closes once.
                let (done, after) = std::sync::mpsc::channel();
                self.start_draft_write(Some(done));
                job.after = Some(after);
            } else {
                self.save_draft();
            }
        }
        self.reconcile_cold();
        let refreshed = self
            .store
            .sessions_cache
            .borrow_mut()
            .refresh(&self.chats.sessions);
        let Some(refresh) = refreshed else {
            self.refuse_save();
            return;
        };
        self.store
            .save_stats
            .session_serializations
            .set(self.store.save_stats.session_serializations.get() + refresh.encoded);
        let rest_store = self.store_view::<&[Session]>(&[]);
        let rest_json = if self.store.session_only_writer {
            journal::disk_rest_json(&self.store.path, self.chats.serial())
        } else {
            None
        }
        .or_else(|| serde_json::to_string(&rest_store).ok());
        let Some(rest_json) = rest_json else {
            self.refuse_save();
            return;
        };
        let digest = journal::snapshot_digest(&rest_json, refresh.list_fingerprint);
        let needs_journal = !self.store.journal_ready.get() || !self.store.log_path.exists();
        if digest == self.store.saved_digest.get()
            && !needs_journal
            && self.store.purge_requested.is_empty()
        {
            // The phone mirror also carries what is not in the store (approvals, the outcome
            // of a phone's request).
            if !self.store.session_only_writer {
                job.companion = self.encode_companion();
            }
            if job.companion.is_some() {
                self.submit_write(job, asynchronous);
            }
            return;
        }
        let order: Vec<&str> = self.chats.sessions.iter().map(|s| s.id.as_str()).collect();
        let delta = {
            let cache = self.store.sessions_cache.borrow();
            journal::delta_payload(
                &refresh.changed,
                |id| cache.patch(id).map(|patch| patch.as_str().to_owned()),
                |id| cache.blob(id).map(|(_, blob)| blob),
                &order,
                &rest_json,
            )
        };
        let Some(delta) = delta else {
            self.refuse_save();
            return;
        };
        let delta_bytes = delta.bytes();
        let small = self.store.snapshot_bytes.get() <= SMALL_COMPACT_BYTES;
        let not_ready = !self.store.journal_ready.get() || !self.store.log_path.exists();
        let delta_trigger = self
            .store
            .journal_delta_bytes
            .get()
            .saturating_add(delta_bytes)
            >= COMPACT_DELTA_BYTES;
        let oversized = delta_bytes >= LOG_THROTTLE_BYTES as u64;
        let compact = self.store.log_checkpoint_due.get()
            || !self.store.purge_requested.is_empty()
            || small
            || not_ready
            || delta_trigger
            || oversized;
        if compact {
            let blobs = self
                .store
                .sessions_cache
                .borrow_mut()
                .blobs(&self.chats.sessions);
            let Some((blobs, _encoded)) = blobs else {
                self.refuse_save();
                return;
            };
            let Some(payload) = self.encode_main(blobs.clone(), &rest_json) else {
                self.refuse_save();
                return;
            };
            let Some(checkpoint) = journal::checkpoint_payload(&rest_json, blobs) else {
                self.refuse_save();
                return;
            };
            job.main = Some((payload, digest));
            self.store.purge_in_flight = std::mem::take(&mut self.store.purge_requested);
            job.compact = Some(writer::CompactJournal {
                checkpoint,
                keep_delta: true,
                purge: self.store.purge_in_flight.clone(),
            });
        }
        job.delta = Some(delta);
        if !self.store.session_only_writer {
            self.store.session_sync.writing_shared = Some(shared::SharedFields::of(self));
            job.companion = self.encode_companion();
        }
        self.submit_write(job, asynchronous);
    }

    /// A save that could not be encoded: nothing was written, so the cache must not count its
    /// changes as seen, or no later journal line would carry them.
    fn refuse_save(&mut self) {
        self.forget_cached_changes();
        self.store.save_status = SaveStatus::Failed(lumen_i18n::tr(
            "korean.msg.a_transcript_could_not_be_encoded_or_rea",
        ));
    }

    /// The disk copy is older than the cache: encode the whole difference against it again.
    fn forget_cached_changes(&mut self) {
        self.store.sessions_cache.borrow_mut().clear();
        self.store.journal_ready.set(false);
        self.store.log_checkpoint_due.set(true);
    }

    /// Run one write here, or hand it to the writer thread.
    fn submit_write(&mut self, job: writer::WriteJob, asynchronous: bool) {
        if asynchronous {
            let writer = self
                .store
                .writer
                .get_or_insert_with(writer::SaveWorker::spawn);
            if writer.submit(job) {
                self.store.save_status = SaveStatus::Saving;
            } else {
                self.store.writer = None;
                self.store.save_status =
                    SaveStatus::Failed(lumen_i18n::tr("korean.msg.the_save_worker_stopped"));
            }
        } else {
            let done = writer::run(job);
            self.finish_write(done);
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
    fn encode_main(&self, blobs: Vec<Blob>, rest_json: &str) -> Option<MainPayload> {
        let splice = if self.store.session_only_writer {
            let (head, tail) = journal::pretty_rest_splice(rest_json)?;
            Splice::from_parts(head, tail)
        } else {
            self.main_splice()?
        };
        Some(MainPayload::Stream { splice, blobs })
    }

    /// The phone snapshot when it, or the set of other windows, changed.
    fn encode_companion(&self) -> Option<(Arc<CompanionShare>, String, u64)> {
        let json = self.companion_json()?;
        let share = &self.store.companion;
        let digest = lumen_core::textutil::fnv1a64(json.as_bytes()) ^ share.peers_digest();
        (digest != self.store.saved_companion_digest.get())
            .then(|| (Arc::clone(share), json, digest))
    }

    /// `companion-state.json`: what the PWA and remote clients poll.
    pub(crate) fn companion_json(&self) -> Option<String> {
        let pending = self.pending_approvals();
        let approvals = pending
            .iter()
            .map(|item| {
                let diff = item.diff().and_then(phone_diff);
                if diff.as_ref().is_some_and(|(_, cut)| *cut) {
                    self.keep_whole_diff_for_phones(item);
                }
                let mut card = serde_json::json!({
                    "diff": diff.as_ref().map(|(text, _)| text),
                    "diff_truncated": diff.as_ref().is_some_and(|(_, cut)| *cut),
                    "id": item.id,
                    "tool": item.tool,
                    "detail": crate::approval_reading::approval_shown_text(&item.detail),
                    "session": self.approval_session(item),
                    "subagent": self.approval_subagent(item.id).map(|who| who.label),
                });
                let extra = self.approval_extra(item.id);
                match extra.kind {
                    lumen_provider::ApprovalKind::Secret(ask) => {
                        card["kind"] = "secret".into();
                        card["secret"] = ask.name.into();
                        card["reason"] = ask.reason.into();
                        card["as_file"] = ask.as_file.into();
                    }
                    lumen_provider::ApprovalKind::ManualStep { instructions } => {
                        card["kind"] = "step".into();
                        card["instructions"] = instructions.into();
                    }
                    // The plan is what gets approved.
                    lumen_provider::ApprovalKind::PlanReview { markdown } => {
                        card["detail"] = markdown.into();
                    }
                    _ => {
                        // What the computer's card says above the request, in its words; the
                        // phone words only the undo answer itself.
                        if let Some(summary) = self.approval_summary(item.id) {
                            card["headline"] = summary.headline.into();
                            if let Some(undo) = summary.undo {
                                card["undo"] = match undo {
                                    crate::Undo::All => "all",
                                    crate::Undo::Files => "files",
                                    crate::Undo::No => "no",
                                }
                                .into();
                            }
                        }
                        if let Some(risk) = self.approval_risk(item.id) {
                            card["risk"] = lumen_i18n::tr(risk.message_key()).into();
                        }
                        if let Some(reach) = self.approval_reach(item.id) {
                            card["reach"] = reach.into();
                        }
                        if self.approval_is_unknown(item.id) {
                            card["unknown"] = lumen_i18n::tr("permission.card.unknown").into();
                        }
                        if let Some(reason) = extra.context.reason {
                            card["reason"] = reason.into();
                        }
                        if let Some(why) = self.approval_default_why(item.id) {
                            card["why"] = why.into();
                        }
                        if extra.context.leaves {
                            card["leaves_sandbox"] = true.into();
                        }
                        if extra.context.network {
                            card["needs_network"] = true.into();
                        }
                        if !extra.context.secrets.is_empty() {
                            card["gets_secrets"] = extra.context.secrets.into();
                        }
                    }
                }
                // Words no card shows whole are not approved from a phone either.
                if item.preview.is_none() && self.approval_cut_short(item.id) {
                    card["hidden"] = true.into();
                }
                let unseen = self.unseen_for_phone(item.id);
                if !unseen.is_empty() {
                    card["unseen"] = unseen.into();
                }
                card
            })
            .collect::<Vec<_>>();
        self.retire_phone_diffs(&approvals);
        let companion = serde_json::json!({
            "workspace": self.ws.cwd.to_string_lossy(),
            "workspaces": self.phone_workspaces(),
            "projects": self.phone_projects(),
            "machine": self.pane_prefs().mobile_machine_name.trim(),
            "results": self.remote_results(),
            "status": if self.busy() { "working" } else { "idle" },
            "detail": self.status.text(),
            "running_session": self
                .streaming()
                .and_then(|(index, _)| self.chats.sessions.get(index))
                .map(|session| session.id.as_str()),
            "sessions": self.chats.sessions.iter().enumerate().map(|(index, session)| serde_json::json!({
                "id": session.id,
                "title": session.title,
                "unread": session.unread,
                "active": index == self.active_index(),
                "updated": session.updated,
                // A transcript moved out of memory still counts its messages.
                "messages": self.cold_message_count(&session.id).unwrap_or(0) + session.messages.len(),
                "workspace": self.session_home(&session.id),
            })).collect::<Vec<_>>(),
            "approvals": approvals,
        });
        let (json, left_out) = snapshot_share::render(companion).ok()?;
        for item in pending.iter().filter(|item| left_out.contains(&item.id)) {
            self.keep_whole_diff_for_phones(item);
        }
        Some(json)
    }
}

/// Most bytes of an approval's diff in the snapshot; a phone reads a larger one in parts.
const PHONE_DIFF_BYTES: usize = 32 * 1024;

/// An approval preview as unified diff text for the snapshot, and whether it was cut.
fn phone_diff(preview: &lumen_provider::ApprovalPreview) -> Option<(String, bool)> {
    crate::approval_reading::diff_text(preview, PHONE_DIFF_BYTES)
}

#[cfg(test)]
mod phone_diff_tests {
    #[test]
    fn a_write_approval_reaches_the_phone_as_a_line_diff() {
        let preview =
            lumen_provider::text_diff_preview("a.py", Some("x = 1\ny = 2\n"), Some("x = 1\n"));
        let (diff, cut) = super::phone_diff(&preview).expect("diff");
        assert!(
            diff.contains("\n-y = 2\n") && diff.contains(" x = 1\n"),
            "{diff}"
        );
        assert!(diff.starts_with("@@ -1,") && !cut, "{diff}");
    }
}
