//! The save pipeline: debounce, store write under the lock, companion mirror, delta log.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_core::fsutil::ensure_private_dir;
use lumen_core::tabs::TabKind;

use crate::INBOX_TAB;
use crate::SETTINGS_TAB;
use crate::State;
use crate::model::Session;
use crate::types::FocusArea;

use self::store::{PERSIST_VERSION, Store};
use self::stream::{Blob, MainPayload, Splice};
use super::writer::{self, SaveStatus};
use super::*;
use crate::status::{StatusKind, StatusMessage};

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
        self.finish_draft_write_blocking();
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
            self.store.save_status = SaveStatus::Failed(crate::i18n::tr(
                "korean.msg.the_data_folder_is_not_writable",
            ));
            return;
        }
        let now = self.store.clock.now();
        let lock =
            lumen_core::fsutil::FileLock::acquire(&parent.join(STORE_LOCK_FILE), Duration::ZERO);
        if lock.is_none() {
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
                    wrote = true;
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
                self.store.sessions_cache.borrow_mut().clear();
                self.store.journal_ready.set(false);
                self.store.log_checkpoint_due.set(true);
                self.store.save_backoff =
                    (self.store.save_backoff * 2).clamp(SAVE_BACKOFF_MIN, SAVE_BACKOFF_MAX);
                self.store.save_requested = Some(self.store.clock.now());
                self.status = StatusMessage::save_failed(crate::i18n::tr_with(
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
                    TabKind::Terminal | TabKind::Diff | TabKind::Browser | TabKind::Editor(_) => {
                        None
                    }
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
            split_diff: self.split_diff_record(),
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
            workspace_sessions: ws_state::map_without_active(&self.workspace_sessions, &self.cwd),
            diag_completed: self.diag.completed,
            vim_mode: self.vim_mode,
            format_on_save: self.format_on_save,
            hide_turn_diffs: self.hide_turn_diffs,
            remote_schemas: self.remote_schemas,
            tool_models: self.chat_only_picked && self.provider == "opengateway",
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one save pipeline: change detection, delta build, compaction decision and handoff"
    )]
    pub(super) fn save_locked(
        &mut self,
        parent: &Path,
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
            .refresh(&self.sessions);
        let Some(refresh) = refreshed else {
            self.store.save_status = SaveStatus::Failed(crate::i18n::tr(
                "korean.msg.a_transcript_could_not_be_encoded_or_rea",
            ));
            return;
        };
        self.store
            .save_stats
            .session_serializations
            .set(self.store.save_stats.session_serializations.get() + refresh.encoded);
        let rest_store = self.store_view::<&[Session]>(&[]);
        let rest_json = if self.store.session_only_writer {
            journal::disk_rest_json(&self.store.path, self.counter)
        } else {
            None
        }
        .or_else(|| serde_json::to_string(&rest_store).ok());
        let Some(rest_json) = rest_json else {
            self.store.save_status = SaveStatus::Failed(crate::i18n::tr(
                "korean.msg.a_transcript_could_not_be_encoded_or_rea",
            ));
            return;
        };
        let digest = journal::snapshot_digest(&rest_json, refresh.list_fingerprint);
        let needs_journal = !self.store.journal_ready.get() || !self.store.log_path.exists();
        if digest == self.store.saved_digest.get() && !needs_journal {
            // The phone mirror also carries what is not in the store (approvals, the outcome
            // of a phone's request).
            if !self.store.session_only_writer {
                job.companion = self.encode_companion(parent);
            }
            if job.companion.is_some() {
                self.submit_write(job, asynchronous);
            }
            return;
        }
        let order: Vec<&str> = self.sessions.iter().map(|s| s.id.as_str()).collect();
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
            self.store.save_status = SaveStatus::Failed(crate::i18n::tr(
                "korean.msg.a_transcript_could_not_be_encoded_or_rea",
            ));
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
        let compact =
            self.store.log_checkpoint_due.get() || small || not_ready || delta_trigger || oversized;
        if compact {
            let (blobs, _encoded) =
                match self.store.sessions_cache.borrow_mut().blobs(&self.sessions) {
                    Some(blobs) => blobs,
                    None => {
                        self.store.save_status = SaveStatus::Failed(crate::i18n::tr(
                            "korean.msg.a_transcript_could_not_be_encoded_or_rea",
                        ));
                        return;
                    }
                };
            let Some(payload) = self.encode_main(blobs.clone(), &rest_json) else {
                self.store.save_status = SaveStatus::Failed(crate::i18n::tr(
                    "korean.msg.a_transcript_could_not_be_encoded_or_rea",
                ));
                return;
            };
            let Some(checkpoint) = journal::checkpoint_payload(&rest_json, blobs) else {
                self.store.save_status = SaveStatus::Failed(crate::i18n::tr(
                    "korean.msg.a_transcript_could_not_be_encoded_or_rea",
                ));
                return;
            };
            job.main = Some((payload, digest));
            job.compact = Some(writer::CompactJournal {
                checkpoint,
                keep_delta: true,
            });
        }
        job.delta = Some(delta);
        if !self.store.session_only_writer {
            job.companion = self.encode_companion(parent);
        }
        self.submit_write(job, asynchronous);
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
                    SaveStatus::Failed(crate::i18n::tr("korean.msg.the_save_worker_stopped"));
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

    /// `companion-state.json`: what the PWA and remote clients poll.
    pub(crate) fn companion_json(&self) -> Option<String> {
        let approvals = self
            .pending_approvals()
            .into_iter()
            .map(|item| {
                let diff = item.preview.as_ref().and_then(phone_diff);
                let mut card = serde_json::json!({
                    "diff": diff.as_ref().map(|(text, _)| text),
                    "diff_truncated": diff.as_ref().is_some_and(|(_, cut)| *cut),
                    "id": item.id,
                    "tool": item.tool,
                    "detail": item.detail,
                    "session": self.approval_session(&item),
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
                    _ => {
                        if extra.context.network {
                            card["needs_network"] = true.into();
                        }
                        if !extra.context.secrets.is_empty() {
                            card["gets_secrets"] = extra.context.secrets.into();
                        }
                    }
                }
                card
            })
            .collect::<Vec<_>>();
        let companion = serde_json::json!({
            "workspace": self.cwd.to_string_lossy(),
            "workspaces": self.phone_workspaces(),
            "projects": self.phone_projects(),
            "machine": self.pane_prefs().mobile_machine_name.trim(),
            "results": self.remote_results(),
            "status": if self.busy() { "working" } else { "idle" },
            "detail": self.status.text(),
            "running_session": self
                .streaming()
                .and_then(|(index, _)| self.sessions.get(index))
                .map(|session| session.id.as_str()),
            "sessions": self.sessions.iter().enumerate().map(|(index, session)| serde_json::json!({
                "id": session.id,
                "title": session.title,
                "unread": session.unread,
                "active": index == self.active_index(),
                "updated": session.updated,
                "messages": session.messages.len(),
                "workspace": self.session_home(&session.id),
            })).collect::<Vec<_>>(),
            "approvals": approvals,
        });
        serde_json::to_string_pretty(&companion).ok()
    }
}

/// Most bytes of an approval's diff sent to a phone.
const PHONE_DIFF_BYTES: usize = 32 * 1024;

/// An approval preview as unified diff text for the phone, and whether it was cut.
fn phone_diff(preview: &lumen_provider::ApprovalPreview) -> Option<(String, bool)> {
    use lumen_provider::ChangeKindLine;
    let mut out = String::new();
    let mut cut = preview.truncated;
    'files: for file in &preview.files {
        for hunk in &file.hunks {
            // The file name sits on the hunk line, so several files stay apart.
            let header = format!(
                "@@ -{},{} +{},{} @@ {}\n",
                hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count, file.path
            );
            out.push_str(&header);
            for line in &hunk.lines {
                if out.len() + line.text.len() > PHONE_DIFF_BYTES {
                    cut = true;
                    break 'files;
                }
                out.push(match line.kind {
                    ChangeKindLine::Context => ' ',
                    ChangeKindLine::Added => '+',
                    ChangeKindLine::Removed => '-',
                });
                out.push_str(line.text.trim_end_matches(['\n', '\r']));
                out.push('\n');
            }
        }
    }
    (!out.is_empty()).then_some((out, cut))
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
