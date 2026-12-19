//! The cleanup dialog: lists the worktrees that could be removed with the evidence for each
//! (merged into the base branch, clean, ahead/behind, age), asks once more before it deletes
//! anything and removes the confirmed ones on a worker.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use lumen_core::jobs::{Job, JobPoll};
use lumen_input::KeyInput;
use lumen_workspace::worktree_scan::{self, Evidence};

use super::dialog::NavOverlay;
use crate::State;
use crate::status::StatusMessage;

/// Rows the dialog draws at once.
pub const CLEANUP_ROWS: usize = 7;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CleanupPhase {
    /// Choosing worktrees.
    #[default]
    Pick,
    /// Reviewing the choice before anything is deleted.
    Confirm,
    Removing,
    Done,
}

/// How a piece of evidence reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidenceTone {
    /// Supports removing (merged, clean).
    Good,
    /// Work would be lost (uncommitted, unpushed).
    Warn,
    Neutral,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceTag {
    pub text: String,
    pub tone: EvidenceTone,
}

/// One row of the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanupRowView {
    pub path: String,
    pub name: String,
    pub branch: String,
    pub selected: bool,
    pub cursor: bool,
    /// Merged, clean and fully pushed: removing loses nothing.
    pub safe: bool,
    /// Why it cannot be removed (locked); such a row cannot be selected.
    pub blocked: Option<String>,
    pub tags: Vec<EvidenceTag>,
}

/// What the dialog draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanupView {
    pub phase: CleanupPhase,
    /// The visible window of rows (the picking list, or the confirm list).
    pub rows: Vec<CleanupRowView>,
    pub total: usize,
    pub offset: usize,
    pub selected: usize,
    pub safe: usize,
    /// Selected worktrees whose uncommitted changes would be discarded.
    pub discarding: usize,
    pub scanning: bool,
    pub progress: String,
    pub results: Vec<String>,
}

#[derive(Clone, Debug)]
struct Candidate {
    path: PathBuf,
    root: PathBuf,
    base: String,
    branch: Option<String>,
    evidence: Evidence,
    locked: bool,
    sleeping: bool,
    archived: bool,
    selected: bool,
}

impl Candidate {
    fn safe(&self) -> bool {
        !self.locked
            && self.evidence.merged
            && self.evidence.dirty == 0
            && self.evidence.ahead.unwrap_or(0) == 0
    }
}

struct RemoveRun {
    job: Job<Vec<String>>,
    progress: Arc<Mutex<String>>,
}

#[derive(Default)]
pub(crate) struct CleanupState {
    candidates: Vec<Candidate>,
    cursor: usize,
    phase: CleanupPhase,
    run: Option<RemoveRun>,
    results: Vec<String>,
}

impl std::fmt::Debug for CleanupState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CleanupState")
            .field("candidates", &self.candidates.len())
            .field("phase", &self.phase)
            .finish_non_exhaustive()
    }
}

/// `3d ago`, `2h ago`, `just now`.
pub(crate) fn age_label(now: u64, then: u64) -> String {
    let secs = now.saturating_sub(then);
    match secs {
        0..=59 => "just now".to_owned(),
        60..=3599 => format!("{}m ago", secs / 60),
        3600..=86_399 => format!("{}h ago", secs / 3600),
        86_400..=2_591_999 => format!("{}d ago", secs / 86_400),
        2_592_000..=31_535_999 => format!("{}mo ago", secs / 2_592_000),
        _ => format!("{}y ago", secs / 31_536_000),
    }
}

fn tags_for(candidate: &Candidate, now: u64) -> Vec<EvidenceTag> {
    let evidence = &candidate.evidence;
    let tag = |text: String, tone| EvidenceTag { text, tone };
    let mut tags = Vec::new();
    if candidate.archived {
        tags.push(tag("Archived".to_owned(), EvidenceTone::Neutral));
    } else if candidate.sleeping {
        tags.push(tag("Sleeping".to_owned(), EvidenceTone::Neutral));
    }
    if evidence.merged {
        tags.push(tag(
            format!("Merged into {}", candidate.base),
            EvidenceTone::Good,
        ));
    } else {
        tags.push(tag("Not merged".to_owned(), EvidenceTone::Neutral));
    }
    if evidence.dirty == 0 {
        tags.push(tag("Clean".to_owned(), EvidenceTone::Good));
    } else {
        tags.push(tag(
            format!("{} uncommitted", evidence.dirty),
            EvidenceTone::Warn,
        ));
    }
    match (evidence.ahead, evidence.behind) {
        (Some(ahead), behind) => {
            if ahead > 0 {
                tags.push(tag(format!("{ahead} unpushed"), EvidenceTone::Warn));
            }
            if let Some(behind) = behind.filter(|n| *n > 0) {
                tags.push(tag(format!("{behind} behind"), EvidenceTone::Neutral));
            }
        }
        (None, _) if !evidence.merged => {
            tags.push(tag("No upstream".to_owned(), EvidenceTone::Warn));
        }
        (None, _) => {}
    }
    if let Some(time) = evidence.last_commit {
        tags.push(tag(age_label(now, time), EvidenceTone::Neutral));
    }
    tags
}

impl State {
    /// Candidates from the current scan, keeping the choices already made.
    fn build_cleanup_candidates(&self) -> Vec<Candidate> {
        let previous = &self.nav.cleanup.candidates;
        let mut out = Vec::new();
        for repo in &self.nav.list.repos {
            for item in &repo.items {
                let path = &item.entry.path;
                if *path == repo.root || self.cwd.starts_with(path) {
                    continue;
                }
                let key = path.to_string_lossy().into_owned();
                let selected = previous
                    .iter()
                    .find(|old| old.path == *path)
                    .is_some_and(|old| old.selected);
                out.push(Candidate {
                    path: path.clone(),
                    root: repo.root.clone(),
                    base: repo.base.clone(),
                    branch: item.entry.branch.clone(),
                    evidence: item.evidence.clone(),
                    locked: item.entry.locked,
                    sleeping: self.nav.list.prefs.sleeping.contains(&key),
                    archived: self.nav.list.prefs.archived.contains(&key),
                    selected,
                });
            }
        }
        // Removable-for-free first, then the rest by age (oldest first: likeliest abandoned).
        out.sort_by(|a, b| {
            b.safe()
                .cmp(&a.safe())
                .then(a.evidence.last_commit.cmp(&b.evidence.last_commit))
                .then(a.path.cmp(&b.path))
        });
        out
    }

    pub fn open_cleanup(&mut self) {
        self.nav.cleanup = CleanupState::default();
        self.nav.cleanup.candidates = self.build_cleanup_candidates();
        self.nav.overlay = NavOverlay::Cleanup;
        self.request_workspace_scan();
    }

    /// A scan landed while the dialog may be open: refresh its rows.
    pub(super) fn cleanup_refresh_candidates(&mut self) {
        self.prune_nav_marks();
        if self.nav.overlay != NavOverlay::Cleanup || self.nav.cleanup.phase != CleanupPhase::Pick {
            return;
        }
        self.nav.cleanup.candidates = self.build_cleanup_candidates();
        let last = self.nav.cleanup.candidates.len().saturating_sub(1);
        self.nav.cleanup.cursor = self.nav.cleanup.cursor.min(last);
    }

    /// The dialog as drawn; `None` while it is closed.
    pub fn cleanup_view(&self) -> Option<CleanupView> {
        if self.nav.overlay != NavOverlay::Cleanup {
            return None;
        }
        let cleanup = &self.nav.cleanup;
        let now = lumen_core::timeutil::now_secs();
        let confirming = cleanup.phase != CleanupPhase::Pick;
        let listed: Vec<(usize, &Candidate)> = cleanup
            .candidates
            .iter()
            .enumerate()
            .filter(|(_, candidate)| !confirming || candidate.selected)
            .collect();
        let cursor_pos = listed
            .iter()
            .position(|(index, _)| *index == cleanup.cursor)
            .unwrap_or(0);
        let offset = cursor_pos.saturating_sub(CLEANUP_ROWS - 1);
        let rows = listed
            .iter()
            .skip(offset)
            .take(CLEANUP_ROWS)
            .map(|(index, candidate)| CleanupRowView {
                path: candidate.path.to_string_lossy().into_owned(),
                name: candidate
                    .path
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
                branch: candidate.branch.clone().unwrap_or_default(),
                selected: candidate.selected,
                cursor: *index == cleanup.cursor && !confirming,
                safe: candidate.safe(),
                blocked: candidate.locked.then(|| "Locked".to_owned()),
                tags: tags_for(candidate, now),
            })
            .collect();
        let progress = cleanup
            .run
            .as_ref()
            .and_then(|run| run.progress.lock().ok().map(|text| text.clone()))
            .unwrap_or_default();
        Some(CleanupView {
            phase: cleanup.phase,
            rows,
            total: listed.len(),
            offset,
            selected: cleanup.candidates.iter().filter(|c| c.selected).count(),
            safe: cleanup.candidates.iter().filter(|c| c.safe()).count(),
            discarding: cleanup
                .candidates
                .iter()
                .filter(|c| c.selected && c.evidence.dirty > 0)
                .count(),
            scanning: self.nav.list.scanning(),
            progress,
            results: cleanup.results.clone(),
        })
    }

    pub fn cleanup_move(&mut self, delta: i32) {
        let cleanup = &mut self.nav.cleanup;
        if cleanup.phase != CleanupPhase::Pick || cleanup.candidates.is_empty() {
            return;
        }
        let last = cleanup.candidates.len() as i32 - 1;
        cleanup.cursor = (cleanup.cursor as i32 + delta).clamp(0, last) as usize;
    }

    /// Put the cursor on the row of `path` (a click) and toggle it.
    pub fn cleanup_toggle_path(&mut self, path: &str) {
        let cleanup = &mut self.nav.cleanup;
        if cleanup.phase != CleanupPhase::Pick {
            return;
        }
        if let Some(index) = cleanup
            .candidates
            .iter()
            .position(|candidate| candidate.path.to_string_lossy() == path)
        {
            cleanup.cursor = index;
            self.cleanup_toggle_cursor();
        }
    }

    pub fn cleanup_toggle_cursor(&mut self) {
        let cleanup = &mut self.nav.cleanup;
        if cleanup.phase != CleanupPhase::Pick {
            return;
        }
        if let Some(candidate) = cleanup.candidates.get_mut(cleanup.cursor)
            && !candidate.locked
        {
            candidate.selected = !candidate.selected;
        }
    }

    /// Tick every row whose removal loses nothing.
    pub fn cleanup_select_safe(&mut self) {
        if self.nav.cleanup.phase != CleanupPhase::Pick {
            return;
        }
        for candidate in &mut self.nav.cleanup.candidates {
            candidate.selected = candidate.safe();
        }
    }

    /// Go from picking to the confirmation step.
    pub fn cleanup_review(&mut self) {
        let cleanup = &mut self.nav.cleanup;
        if cleanup.phase != CleanupPhase::Pick {
            return;
        }
        if cleanup
            .candidates
            .iter()
            .any(|candidate| candidate.selected)
        {
            cleanup.phase = CleanupPhase::Confirm;
        } else {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.select_a_workspace_to_remove_first",
            ));
        }
    }

    pub fn cleanup_back(&mut self) {
        if self.nav.cleanup.phase == CleanupPhase::Confirm {
            self.nav.cleanup.phase = CleanupPhase::Pick;
        }
    }

    /// Remove the confirmed worktrees on a worker.
    pub fn cleanup_confirm(&mut self) {
        let cleanup = &mut self.nav.cleanup;
        if cleanup.phase != CleanupPhase::Confirm {
            return;
        }
        let jobs: Vec<Candidate> = cleanup
            .candidates
            .iter()
            .filter(|candidate| candidate.selected)
            .cloned()
            .collect();
        let progress = Arc::new(Mutex::new(String::from("Removing…")));
        let worker_progress = Arc::clone(&progress);
        cleanup.phase = CleanupPhase::Removing;
        cleanup.run = Some(RemoveRun {
            job: Job::spawn(move || remove_worker(&jobs, &worker_progress)),
            progress,
        });
    }

    pub(super) fn poll_cleanup(&mut self) -> bool {
        let Some(run) = self.nav.cleanup.run.take() else {
            return false;
        };
        match run.job.poll() {
            JobPoll::Pending => {
                self.nav.cleanup.run = Some(run);
                true
            }
            JobPoll::Done(results) => {
                let failed = results
                    .iter()
                    .filter(|line| line.starts_with("Failed"))
                    .count();
                self.status = if failed == 0 {
                    StatusMessage::success(crate::i18n::tr_args(
                        "state.msg.removed_arg0_workspaces",
                        &[(
                            "arg0",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&(results.len()))),
                        )],
                    ))
                } else {
                    StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.failed_workspaces_could_not_be_removed",
                        &[(
                            "failed",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&failed)),
                        )],
                    ))
                };
                self.nav.cleanup.results = results;
                self.nav.cleanup.phase = CleanupPhase::Done;
                self.nav
                    .cleanup
                    .candidates
                    .retain(|candidate| !candidate.selected);
                self.nav.cleanup.cursor = 0;
                self.request_workspace_scan();
                true
            }
            JobPoll::Lost => {
                self.nav.cleanup.results =
                    vec!["Failed: the removal stopped unexpectedly".to_owned()];
                self.nav.cleanup.phase = CleanupPhase::Done;
                true
            }
        }
    }

    pub(super) fn cleanup_pending(&self) -> bool {
        self.nav.cleanup.run.is_some()
    }

    /// Keys while the dialog is open; always consumed.
    pub(super) fn cleanup_key(&mut self, key: &KeyInput) {
        match self.nav.cleanup.phase {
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
            CleanupPhase::Pick => match key {
                KeyInput::Escape => self.close_nav_overlay(),
                KeyInput::Up => self.cleanup_move(-1),
                KeyInput::Down => self.cleanup_move(1),
                KeyInput::PageUp => self.cleanup_move(-(CLEANUP_ROWS as i32)),
                KeyInput::PageDown => self.cleanup_move(CLEANUP_ROWS as i32),
                KeyInput::Enter => self.cleanup_review(),
                KeyInput::Text(text) if text == " " => self.cleanup_toggle_cursor(),
                KeyInput::Text(text) if text == "a" => self.cleanup_select_safe(),
                _ => {}
            },
        }
    }
}

/// Worker half: remove each confirmed worktree and report one line per worktree.
fn remove_worker(jobs: &[Candidate], progress: &Mutex<String>) -> Vec<String> {
    let mut results = Vec::new();
    for (index, candidate) in jobs.iter().enumerate() {
        let name = candidate
            .path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        if let Ok(mut slot) = progress.lock() {
            *slot = format!("Removing {name} ({} of {})", index + 1, jobs.len());
        }
        // A worktree with uncommitted changes needs `--force`: the confirmation said so.
        let force = candidate.evidence.dirty > 0;
        let outcome = worktree_scan::remove(
            &candidate.root,
            &candidate.path,
            candidate.branch.as_deref(),
            force,
        );
        results.push(match outcome {
            Ok(()) => format!("Removed {name}"),
            Err(reason) => format!("Failed {name}: {reason}"),
        });
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_read_in_the_largest_unit() {
        assert_eq!(age_label(100, 100), "just now");
        assert_eq!(age_label(1000, 100), "15m ago");
        assert_eq!(age_label(100_000, 100), "1d ago");
        assert_eq!(age_label(40_000_000, 100), "1y ago");
    }
}
