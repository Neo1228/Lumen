//! Keeping the panel's picture of the repository current: a silent read on a worker thread when
//! the panel shows, after every change command and every few seconds while it stays visible.

use std::time::Instant;

use lumen_core::jobs::{Job, JobPoll};

use super::read::{ScmReadError, ScmReadRequest, list_refs, read_repository};
use super::{InspectorTab, REFRESH_EVERY, RefreshJob, RefsJob, ScmLoad, ScmState};
use crate::State;

impl State {
    /// True while a repository read or refs read the panel started is still running.
    pub(crate) fn scm_pending(&self) -> bool {
        self.scm.refresh.is_some() || self.scm.refs_job.is_some() || !self.scm.depth.jobs.is_empty()
    }

    fn scm_visible(&self) -> bool {
        self.panel_has_inspector_focus()
    }

    /// Read the repository now unless a read is fresh enough: the panel was just shown.
    pub fn scm_refresh(&mut self) {
        let stale = self
            .scm
            .last_read
            .is_none_or(|at| at.elapsed() >= REFRESH_EVERY);
        if stale || self.scm.cwd != self.cwd {
            self.scm_refresh_now();
        }
    }

    /// Read the repository now (after a change command, or on the refresh button).
    pub fn scm_refresh_now(&mut self) {
        if self.scm.pinned {
            return;
        }
        if self.scm.cwd != self.cwd {
            self.scm_reset_for_workspace();
        }
        if self.scm.refresh.is_some() {
            // A read that started before the change may miss it: read again when it ends.
            self.scm.refresh_wanted = true;
            return;
        }
        if self.scm.snapshot.is_none() {
            self.scm.load = ScmLoad::Loading;
        }
        let request = ScmReadRequest {
            cwd: self.cwd.clone(),
            base_pick: self.scm.base_pick.clone(),
            load_notes: (!self.scm.notes.is_loaded()).then(|| self.data_dir.clone()),
            timeout: self.shell_timeout,
        };
        let cwd = request.cwd.clone();
        self.scm.refresh = Some(RefreshJob {
            cwd,
            job: Job::spawn(crate::i18n::inherit(move || read_repository(&request))),
        });
        self.scm.last_read = Some(Instant::now());
    }

    /// A different workspace is open: the old repository's facts do not apply.
    fn scm_reset_for_workspace(&mut self) {
        let tab = self.scm.tab;
        let pinned = self.scm.pinned;
        let collapsed = std::mem::take(&mut self.scm.collapsed);
        let tree_mode = self.scm.tree_mode;
        self.scm = ScmState {
            tab,
            pinned,
            collapsed,
            tree_mode,
            // Directory rows are relative to the previous repository: carrying them over
            // both collapses unrelated paths in the new tree and grows without bound.
            collapsed_dirs: std::collections::HashSet::new(),
            cwd: self.cwd.clone(),
            depth: super::ScmDepth {
                view: self.scm.depth.view,
                ..super::ScmDepth::default()
            },
            ..ScmState::default()
        };
    }

    /// Poll the panel's reads from `tick`. `true` when something on screen changed.
    pub(crate) fn poll_scm(&mut self) -> bool {
        let mut changed = self.scm_poll_ai_commit();
        changed |= self.forge_poll_ai_pr();
        changed |= self.poll_depth();
        if self.scm.pinned {
            return changed;
        }
        let focused = self.window_focused();
        if focused && !self.scm.window_focused {
            self.scm.window_focused = true;
            if self.scm_visible() {
                self.scm_refresh_now();
            }
            changed = true;
        } else if !focused && self.scm.window_focused {
            self.scm.window_focused = false;
        }
        if self.scm.cwd != self.cwd && (self.scm.snapshot.is_some() || self.scm.diff.is_some()) {
            self.scm_reset_for_workspace();
            changed = true;
        }
        if let Some(running) = self.scm.refresh.take() {
            match running.job.poll() {
                JobPoll::Pending => self.scm.refresh = Some(running),
                JobPoll::Lost => {
                    self.scm.load = ScmLoad::Failed(crate::i18n::tr(
                        "korean.msg.the_git_read_stopped_unexpectedly",
                    ));
                    changed = true;
                }
                JobPoll::Done(result) => {
                    if running.cwd == self.cwd {
                        changed |= self.scm_apply_read(result);
                    }
                    if self.scm.refresh_wanted {
                        self.scm.refresh_wanted = false;
                        self.scm_refresh_now();
                    }
                }
            }
        }
        if let Some(running) = self.scm.refs_job.take() {
            match running.job.poll() {
                JobPoll::Pending => self.scm.refs_job = Some(running),
                JobPoll::Lost => {}
                JobPoll::Done(refs) => {
                    if running.cwd == self.cwd {
                        self.scm.refs = refs;
                        changed = true;
                    }
                }
            }
        }
        if self.scm_visible()
            && self.scm.refresh.is_none()
            && !self.scm.ops.running
            && self
                .scm
                .last_read
                .is_none_or(|at| at.elapsed() >= REFRESH_EVERY)
        {
            self.scm_refresh_now();
        }
        changed
    }

    fn scm_apply_read(&mut self, result: Result<super::read::ScmRead, ScmReadError>) -> bool {
        self.scm.cwd = self.cwd.clone();
        match result {
            Err(ScmReadError::NotRepo) => {
                let changed = self.scm.load != ScmLoad::NotRepo || self.scm.snapshot.is_some();
                self.scm.load = ScmLoad::NotRepo;
                self.scm.snapshot = None;
                self.scm.compare = None;
                changed
            }
            Err(ScmReadError::Failed(said)) => {
                let next = ScmLoad::Failed(said);
                let changed = self.scm.load != next;
                self.scm.load = next;
                changed
            }
            Ok(read) => {
                let mut changed = self.scm.load != ScmLoad::Ready;
                self.scm.load = ScmLoad::Ready;
                if let Some(notes) = read.notes {
                    self.scm.notes.install(&read.snapshot.root, notes);
                    changed = true;
                }
                let status_changed = self.scm.snapshot.as_ref() != Some(&read.snapshot);
                changed |= status_changed || self.scm.compare != read.compare;
                changed |= self.scm.base_default != read.base;
                let head_moved = self
                    .scm
                    .snapshot
                    .as_ref()
                    .is_some_and(|old| old.head != read.snapshot.head);
                self.scm.snapshot = Some(read.snapshot);
                if head_moved && self.scm.scope == super::ChangeScope::LastCommit {
                    self.scm_reread_scope();
                }
                self.scm.compare = read.compare;
                self.scm.base_default = read.base;
                if status_changed {
                    self.scm_select_prune();
                    self.scm_clamp_scroll();
                    if self.scm.diff.is_some() {
                        self.reload_diff();
                    }
                }
                changed
            }
        }
    }

    fn scm_clamp_scroll(&mut self) {
        let (content, view) = self.scm.extent.get();
        self.scm.scroll = self.scm.scroll.clamp(0.0, (content - view).max(0.0));
    }

    /// Read the branch names for the base picker.
    pub(crate) fn scm_load_refs(&mut self) {
        if self.scm.pinned || self.scm.refs_job.is_some() {
            return;
        }
        let root = self.scm_root();
        let cwd = self.cwd.clone();
        let timeout = self.shell_timeout;
        self.scm.refs_job = Some(RefsJob {
            cwd,
            job: Job::spawn(crate::i18n::inherit(move || list_refs(&root, timeout))),
        });
    }

    /// A tab other than Source Control became the visible one: the diff of the panel stays open
    /// for when it comes back.
    pub fn scm_tab_is(&self, tab: InspectorTab) -> bool {
        self.scm.tab == tab
    }
}
