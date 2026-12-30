//! The dialog's actions on `State`.

use super::*;

impl State {
    pub fn cleanup_move(&mut self, delta: i32) {
        if self.ws.nav.cleanup.phase != CleanupPhase::Pick {
            return;
        }
        let len = self.cleanup_listed().len();
        if len == 0 {
            return;
        }
        let cleanup = &mut self.ws.nav.cleanup;
        cleanup.cursor = (cleanup.cursor as i32 + delta).clamp(0, len as i32 - 1) as usize;
    }

    /// Put the cursor on the row of `path` (a click) and toggle it.
    pub fn cleanup_toggle_path(&mut self, path: &str) {
        if self.ws.nav.cleanup.phase != CleanupPhase::Pick {
            return;
        }
        let listed = self.cleanup_listed();
        if let Some(position) = listed.iter().position(|index| {
            self.ws.nav.cleanup.candidates[*index]
                .path
                .to_string_lossy()
                == path
        }) {
            self.ws.nav.cleanup.cursor = position;
            self.cleanup_toggle_cursor();
        }
    }

    pub fn cleanup_toggle_cursor(&mut self) {
        if self.ws.nav.cleanup.phase != CleanupPhase::Pick {
            return;
        }
        let listed = self.cleanup_listed();
        let cleanup = &mut self.ws.nav.cleanup;
        if let Some(index) = listed.get(cleanup.cursor)
            && let Some(candidate) = cleanup.candidates.get_mut(*index)
            && !candidate.locked
        {
            candidate.selected = !candidate.selected;
        }
    }

    /// Tick every row whose removal loses nothing.
    pub fn cleanup_select_safe(&mut self) {
        if self.ws.nav.cleanup.phase != CleanupPhase::Pick {
            return;
        }
        for candidate in &mut self.ws.nav.cleanup.candidates {
            candidate.selected = candidate.safe();
        }
    }

    /// The header checkbox: tick every unlocked listed row, or clear them when all are ticked.
    pub fn cleanup_toggle_all(&mut self) {
        if self.ws.nav.cleanup.phase != CleanupPhase::Pick {
            return;
        }
        let listed = self.cleanup_listed();
        let cleanup = &mut self.ws.nav.cleanup;
        let all = listed
            .iter()
            .map(|index| &cleanup.candidates[*index])
            .filter(|candidate| !candidate.locked)
            .all(|candidate| candidate.selected);
        for index in listed {
            let candidate = &mut cleanup.candidates[index];
            if !candidate.locked {
                candidate.selected = !all;
            }
        }
    }

    pub fn cleanup_set_filter(&mut self, filter: CleanupFilter) {
        let cleanup = &mut self.ws.nav.cleanup;
        if cleanup.phase == CleanupPhase::Pick {
            cleanup.filter = filter;
            cleanup.cursor = 0;
        }
    }

    pub fn cleanup_toggle_sort(&mut self) {
        let cleanup = &mut self.ws.nav.cleanup;
        if cleanup.phase == CleanupPhase::Pick {
            cleanup.newest_first = !cleanup.newest_first;
            cleanup.cursor = 0;
        }
    }

    /// Give or take the keyboard from the search field.
    pub fn cleanup_focus_search(&mut self, focus: bool) {
        if self.ws.nav.cleanup.phase == CleanupPhase::Pick {
            self.ws.nav.cleanup.searching = focus;
        }
    }

    /// Scan the worktrees again (the header's Refresh).
    pub fn cleanup_refresh(&mut self) {
        if self.ws.nav.cleanup.phase == CleanupPhase::Pick {
            self.request_workspace_scan();
        }
    }

    /// Go from picking to the confirmation step.
    pub fn cleanup_review(&mut self) {
        let cleanup = &mut self.ws.nav.cleanup;
        if cleanup.phase != CleanupPhase::Pick {
            return;
        }
        if cleanup
            .candidates
            .iter()
            .any(|candidate| candidate.selected)
        {
            cleanup.phase = CleanupPhase::Confirm;
            cleanup.searching = false;
            cleanup.cursor = 0;
        } else {
            self.status = StatusMessage::info(lumen_i18n::tr(
                "state.msg.select_a_workspace_to_remove_first",
            ));
        }
    }

    pub fn cleanup_back(&mut self) {
        if self.ws.nav.cleanup.phase == CleanupPhase::Confirm {
            self.ws.nav.cleanup.phase = CleanupPhase::Pick;
            self.ws.nav.cleanup.cursor = 0;
        }
    }

    /// An agent, a chat turn (running or queued) or a busy shell works in `path`.
    pub(crate) fn workspace_in_use(&self, path: &std::path::Path) -> bool {
        self.workspace_terminals_busy(path) || self.workspace_has_chat_work(path)
    }

    /// A subagent, or a chat turn running or queued, works in `path` or below it.
    pub(crate) fn workspace_has_chat_work(&self, path: &std::path::Path) -> bool {
        let real = |folder: &std::path::Path| {
            lumen_common::paths::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf())
        };
        let root = real(path);
        let inside =
            |folder: &std::path::Path| folder.starts_with(path) || real(folder).starts_with(&root);
        self.running_agents_in(path) > 0
            || self.chat.turn.running().any(|(_, run)| inside(&run.cwd))
            || self.chat.turn.queue.iter().any(|pending| {
                pending
                    .workspace
                    .as_deref()
                    .is_some_and(|folder| inside(std::path::Path::new(folder)))
            })
    }

    /// Remove the confirmed worktrees on a worker.
    pub fn cleanup_confirm(&mut self) {
        if self.ws.nav.cleanup.phase != CleanupPhase::Confirm {
            return;
        }
        // Work may have started since the list was drawn.
        let busy: Vec<PathBuf> = self
            .ws
            .nav
            .cleanup
            .candidates
            .iter()
            .filter(|candidate| candidate.selected && self.workspace_in_use(&candidate.path))
            .map(|candidate| candidate.path.clone())
            .collect();
        let cleanup = &mut self.ws.nav.cleanup;
        if !busy.is_empty() {
            for candidate in &mut cleanup.candidates {
                if busy.contains(&candidate.path) {
                    candidate.selected = false;
                    candidate.locked = true;
                    candidate.in_use = true;
                }
            }
            cleanup.phase = CleanupPhase::Pick;
            cleanup.cursor = 0;
            self.status = StatusMessage::error(lumen_i18n::tr("cleanup.msg.now_in_use"));
            return;
        }
        let jobs: Vec<Candidate> = cleanup
            .candidates
            .iter()
            .filter(|candidate| candidate.selected)
            .cloned()
            .collect();
        let progress = Arc::new(Mutex::new(lumen_i18n::tr("state_fix.cleanup.starting")));
        let worker_progress = Arc::clone(&progress);
        cleanup.phase = CleanupPhase::Removing;
        let data_dir = self.host.data_dir.clone();
        cleanup.run = Some(RemoveRun {
            job: Job::spawn(lumen_i18n::inherit(move || {
                remove_worker(&data_dir, &jobs, &worker_progress)
            })),
            progress,
        });
    }

    pub(crate) fn poll_cleanup(&mut self) -> bool {
        let Some(run) = self.ws.nav.cleanup.run.take() else {
            return false;
        };
        match run.job.poll() {
            JobPoll::Pending => {
                self.ws.nav.cleanup.run = Some(run);
                true
            }
            JobPoll::Done(results) => {
                let failed = results
                    .iter()
                    .filter(|result| result.outcome != CleanupOutcome::Removed)
                    .count();
                self.status = if failed == 0 {
                    StatusMessage::success(lumen_i18n::tr_args(
                        "a11y_i18n.plural.state.msg.removed_arg0_workspaces",
                        &[(
                            "arg0",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(results.len()))),
                        )],
                    ))
                } else {
                    StatusMessage::error(lumen_i18n::tr_args(
                        "a11y_i18n.plural.state.msg.failed_workspaces_could_not_be_removed",
                        &[(
                            "failed",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&failed)),
                        )],
                    ))
                };
                // A worktree the worker skipped or failed on is still there: keep it listed.
                let kept: Vec<String> = results
                    .iter()
                    .filter(|result| result.outcome != CleanupOutcome::Removed)
                    .map(|result| result.name.clone())
                    .collect();
                self.ws.nav.cleanup.results = results;
                self.ws.nav.cleanup.phase = CleanupPhase::Done;
                let gone: Vec<String> = self
                    .ws
                    .nav
                    .cleanup
                    .candidates
                    .iter()
                    .filter(|candidate| candidate.selected && !kept.contains(&candidate.name()))
                    .map(|candidate| crate::persist::ws_key(&candidate.path))
                    .collect();
                for root in gone {
                    self.drop_workspace_terminals(&root);
                }
                self.ws
                    .nav
                    .cleanup
                    .candidates
                    .retain(|candidate| !candidate.selected || kept.contains(&candidate.name()));
                for candidate in &mut self.ws.nav.cleanup.candidates {
                    candidate.selected = false;
                }
                self.ws.nav.cleanup.cursor = 0;
                self.request_workspace_scan();
                true
            }
            JobPoll::Lost => {
                self.ws.nav.cleanup.results = vec![CleanupResult {
                    outcome: CleanupOutcome::Failed,
                    name: String::new(),
                    text: lumen_i18n::tr("korean.msg.failed_the_removal_stopped_unexpectedly"),
                }];
                self.ws.nav.cleanup.phase = CleanupPhase::Done;
                true
            }
        }
    }

    /// The search field has the keyboard (typed text goes to it, not to the row shortcuts).
    pub(crate) fn cleanup_searching(&self) -> bool {
        self.ws.nav.cleanup.phase == CleanupPhase::Pick && self.ws.nav.cleanup.searching
    }

    pub(crate) fn cleanup_pending(&self) -> bool {
        self.ws.nav.cleanup.run.is_some()
    }

    /// Keys while the dialog is open; always consumed.
    pub(crate) fn cleanup_key(&mut self, key: &KeyInput) {
        match self.ws.nav.cleanup.phase {
            CleanupPhase::Removing => {}
            CleanupPhase::Done => {
                if matches!(key, KeyInput::Escape | KeyInput::Enter) {
                    self.close_nav_overlay();
                }
            }
            CleanupPhase::Confirm => match key {
                KeyInput::Enter => self.cleanup_confirm(),
                KeyInput::Escape | KeyInput::Left | KeyInput::Backspace => self.cleanup_back(),
                _ => {}
            },
            CleanupPhase::Pick if self.ws.nav.cleanup.searching => match key {
                KeyInput::Escape => {
                    // First Escape clears the search, the next one closes the dialog.
                    if self.ws.nav.cleanup.query.is_empty() {
                        self.ws.nav.cleanup.searching = false;
                    } else {
                        self.ws.nav.cleanup.query.clear();
                        self.ws.nav.cleanup.cursor = 0;
                    }
                }
                KeyInput::Enter | KeyInput::Down => self.ws.nav.cleanup.searching = false,
                KeyInput::Backspace => {
                    self.ws.nav.cleanup.query.pop();
                    self.ws.nav.cleanup.cursor = 0;
                }
                KeyInput::Text(text) => {
                    self.ws.nav.cleanup.query.push_str(text);
                    self.ws.nav.cleanup.cursor = 0;
                }
                _ => {}
            },
            CleanupPhase::Pick => match key {
                KeyInput::Escape => self.close_nav_overlay(),
                KeyInput::Up => self.cleanup_move(-1),
                KeyInput::Down => self.cleanup_move(1),
                KeyInput::PageUp => self.cleanup_move(-(CLEANUP_ROWS as i32)),
                KeyInput::PageDown => self.cleanup_move(CLEANUP_ROWS as i32),
                KeyInput::Enter => self.cleanup_review(),
                KeyInput::Text(text) if text == " " => self.cleanup_toggle_cursor(),
                KeyInput::Text(text) if text == "a" => self.cleanup_select_safe(),
                KeyInput::Text(text) if text == "/" => self.ws.nav.cleanup.searching = true,
                KeyInput::Tab => {
                    let filters = CleanupFilter::ALL;
                    let at = filters
                        .iter()
                        .position(|filter| *filter == self.ws.nav.cleanup.filter)
                        .unwrap_or(0);
                    self.cleanup_set_filter(filters[(at + 1) % filters.len()]);
                }
                _ => {}
            },
        }
    }
}
