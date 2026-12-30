//! Running a search: debounce, worker job and result merging.

use super::*;
use crate::workspace_search::SearchPanel;

/// Whether the query of `options` can be searched for; the error says why not.
pub(super) fn check_pattern(options: &SearchOptions) -> Result<(), String> {
    if options.structural {
        StructuralQuery::new(options).map(|_| ())
    } else {
        LinePattern::new(options).map(|_| ())
    }
}

pub(super) fn match_word(count: usize) -> &'static str {
    if count == 1 { "match" } else { "matches" }
}

pub(super) fn file_word(count: usize) -> &'static str {
    if count == 1 { "file" } else { "files" }
}

impl State {
    /// Run the search for the fields as they are now, cancelling any scan in flight.
    pub fn restart_search(&mut self) {
        self.files.search_panel.scheduled = None;
        self.files.search_panel.cancel_search_job();
        let query = self.files.search_panel.query.text().trim().to_owned();
        self.files.search_panel.results.clear();
        self.files.search_panel.collapsed.clear();
        self.files.search_panel.summary = None;
        self.files.search_panel.active = None;
        self.files.search_panel.scroll = 0.0;
        self.files.search_panel.notice = None;
        self.files.search_panel.bump_layout();
        if query.is_empty() {
            self.files.search_panel.phase = SearchPhase::Idle;
            return;
        }
        self.start_search_scan();
    }

    /// Schedule the search for the current fields once typing has been quiet for
    /// [`SEARCH_DEBOUNCE`]. Any scan of the previous query stops now; a further edit pushes the
    /// deadline out, so a burst of keys starts one scan on one thread.
    pub(crate) fn schedule_search_after_edit(&mut self) {
        self.files.search_panel.cancel_search_job();
        self.files.search_panel.results.clear();
        self.files.search_panel.collapsed.clear();
        self.files.search_panel.summary = None;
        self.files.search_panel.active = None;
        self.files.search_panel.scroll = 0.0;
        self.files.search_panel.notice = None;
        self.files.search_panel.phase = SearchPhase::Running;
        self.files.search_panel.scheduled = Some(self.store.clock.now() + SEARCH_DEBOUNCE);
        self.files.search_panel.bump_layout();
    }

    /// Start the scan for the current fields on a worker thread.
    pub(super) fn start_search_scan(&mut self) {
        let options = self.files.search_panel.search_options();
        self.files.search_panel.bad_pattern = false;
        if let Err(error) = check_pattern(&options) {
            self.report_invalid_pattern(&error);
            self.files.search_panel.bad_pattern = true;
            self.files.search_panel.phase =
                SearchPhase::Error(lumen_i18n::error_text::localize(&error));
            return;
        }
        let root =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        // Unbounded: one event per matching file, and a search stops at its result cap.
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let worker_root = root.clone();
        self.files.search_panel.root = Some(root.clone());
        self.files.search_panel.phase = SearchPhase::Running;
        self.files
            .search_panel
            .spawns
            .set(self.files.search_panel.spawns.get() + 1);
        std::thread::spawn(lumen_i18n::inherit(move || {
            let mut emit = |event: SearchEvent| {
                let _ = tx.send(event);
            };
            let _ = lumen_workspace::search::run_search(
                &worker_root,
                &options,
                SearchBackend::Auto,
                &worker_cancel,
                &mut emit,
            );
        }));
        self.files.search_panel.job = Some(SearchJob { rx, cancel, root });
    }

    /// Say in the status line why the query cannot be used.
    pub(super) fn report_invalid_pattern(&mut self, error: &str) {
        self.status = StatusMessage::error(lumen_i18n::tr_with(
            "editor_files.search.invalid_pattern",
            &[("error", &lumen_i18n::error_text::localize(error))],
        ));
    }

    /// Stop the running scan, keeping the matches that already streamed in.
    pub fn search_cancel(&mut self) {
        let was_running =
            self.files.search_panel.job.is_some() || self.files.search_panel.scheduled.is_some();
        self.files.search_panel.scheduled = None;
        self.files.search_panel.cancel_search_job();
        if was_running {
            self.files.search_panel.phase = SearchPhase::Cancelled;
            let matches = self.files.search_panel.match_count();
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.search_cancelled_matches_arg0",
                &[
                    (
                        "matches",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&matches)),
                    ),
                    (
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(match_word(matches)))),
                    ),
                ],
            ));
        }
    }

    /// Drain the scan channel and any replacement job; `true` when anything changed.
    pub(crate) fn poll_search_panel(&mut self) -> bool {
        let mut changed = self.start_due_search();
        changed |= self.poll_search_results();
        changed |= self.poll_search_replace();
        changed
    }

    /// Start the debounced scan once its quiet period has passed.
    pub(super) fn start_due_search(&mut self) -> bool {
        let Some(due) = self.files.search_panel.scheduled else {
            return false;
        };
        if self.store.clock.now() < due {
            return false;
        }
        self.files.search_panel.scheduled = None;
        let query = self.files.search_panel.query.text().trim().to_owned();
        if query.is_empty() {
            self.files.search_panel.phase = SearchPhase::Idle;
        } else {
            self.start_search_scan();
        }
        true
    }

    pub(super) fn poll_search_results(&mut self) -> bool {
        let Some(job) = self.files.search_panel.job.as_ref() else {
            return false;
        };
        let mut events = Vec::new();
        let mut disconnected = false;
        loop {
            match job.rx.try_recv() {
                Ok(event) => events.push(event),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        let job_root = job.root.clone();
        let mut finished: Option<SearchDone> = None;
        let mut changed = false;
        for event in events {
            match event {
                SearchEvent::Matches { path, matches } => {
                    merge_chunk(&mut self.files.search_panel.results, path, matches);
                    self.files.search_panel.bump_layout();
                    changed = true;
                }
                SearchEvent::Done(done) => finished = Some(done),
            }
        }
        if let Some(done) = finished {
            self.files.search_panel.job = None;
            changed |= self.finish_search(done, &job_root);
        } else if disconnected {
            self.files.search_panel.job = None;
            changed |= self.finish_search(
                SearchDone {
                    engine: SearchEngineKind::Walker,
                    truncated: false,
                    error: Some("Search stopped unexpectedly".to_owned()),
                },
                &job_root,
            );
        }
        changed
    }

    pub(super) fn finish_search(&mut self, done: SearchDone, job_root: &std::path::Path) -> bool {
        let current =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        if current != job_root {
            self.files.search_panel.results.clear();
            self.files.search_panel.collapsed.clear();
            self.files.search_panel.summary = None;
            self.files.search_panel.phase = SearchPhase::Idle;
            self.files.search_panel.active = None;
            self.files.search_panel.bump_layout();
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.search_discarded_workspace_changed",
            ));
            return true;
        }
        if let Some(error) = done.error.clone() {
            self.files.search_panel.phase = SearchPhase::Error(error.clone());
            self.files.search_panel.summary = Some(done);
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.search_failed_error",
                &[(
                    "error",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&error)),
                )],
            ));
        } else {
            // The panel's summary line reports counts; the status line is left to replace/undo
            // results and explicit commands so a finished refresh does not overwrite them.
            self.files.search_panel.phase = SearchPhase::Done;
            self.files.search_panel.summary = Some(done);
        }
        true
    }
}

pub(super) fn merge_chunk(
    results: &mut Vec<SearchFileResult>,
    path: String,
    mut matches: Vec<SearchMatch>,
) {
    if matches.is_empty() {
        return;
    }
    matches.sort_by_key(|m| (m.line, m.column, m.match_length));
    match results.binary_search_by(|file| file.path.as_str().cmp(path.as_str())) {
        Ok(index) => {
            if let Some(file) = results.get_mut(index) {
                let existing = std::mem::take(&mut file.matches);
                let mut merged = Vec::with_capacity(existing.len() + matches.len());
                let (mut left, mut right) = (
                    existing.into_iter().peekable(),
                    matches.into_iter().peekable(),
                );
                loop {
                    match (left.peek(), right.peek()) {
                        (Some(a), Some(b)) => {
                            let ka = (a.line, a.column, a.match_length);
                            let kb = (b.line, b.column, b.match_length);
                            if ka <= kb {
                                if let Some(item) = left.next() {
                                    merged.push(item);
                                }
                            } else if let Some(item) = right.next() {
                                merged.push(item);
                            }
                        }
                        (Some(_), None) => {
                            if let Some(item) = left.next() {
                                merged.push(item);
                            }
                        }
                        (None, Some(_)) => {
                            if let Some(item) = right.next() {
                                merged.push(item);
                            }
                        }
                        (None, None) => break,
                    }
                }
                file.matches = merged;
            }
        }
        Err(index) => {
            results.insert(index, SearchFileResult { path, matches });
        }
    }
}

impl SearchPanel {
    pub(super) fn cancel_search_job(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }
}
