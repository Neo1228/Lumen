//! The cleanup dialog: lists the worktrees that could be removed with the evidence for each
//! (merged into the base branch incl. rebase and squash merges, no remote branch, idle days,
//! uncommitted and unpushed work), lets the person filter, search and sort them, asks once more
//! before it deletes anything and removes the confirmed ones on a worker that re-reads each
//! worktree's state right before it deletes it.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use lumen_core::jobs::{Job, JobPoll};
use lumen_input::KeyInput;
use lumen_workspace::worktree_scan::{self, Evidence, MergeKind, RemoteBranch};

use super::dialog::NavOverlay;
use crate::State;
use crate::status::StatusMessage;

mod actions;
mod candidates;
mod remove_worker;
pub(crate) use self::candidates::age_label;
use self::candidates::{ignored_lines, tags_for};
use self::remove_worker::remove_worker;

/// Rows the dialog draws at once.
pub const CLEANUP_ROWS: usize = 9;

/// A worktree with no commit for this long counts as idle (the "Idle 30d+" preset).
pub const CLEANUP_IDLE_DAYS: u64 = 30;
const IDLE_SECS: u64 = CLEANUP_IDLE_DAYS * 86_400;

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

/// The preset chips above the list; each shows how many rows it would list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CleanupFilter {
    #[default]
    All,
    /// Merged into the base branch (merge commit, rebase or squash).
    Merged,
    /// No commit for 30 days or more.
    Idle,
    /// Nothing uncommitted and nothing unpushed.
    Clean,
    /// Uncommitted or unpushed work that removing would lose.
    Changed,
}

impl CleanupFilter {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Merged,
        Self::Idle,
        Self::Clean,
        Self::Changed,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Merged => "merged",
            Self::Idle => "idle",
            Self::Clean => "clean",
            Self::Changed => "changed",
        }
    }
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
    /// The repository the worktree belongs to.
    pub project: String,
    pub selected: bool,
    pub cursor: bool,
    /// Merged, clean and fully pushed: removing loses nothing.
    pub safe: bool,
    /// Why it cannot be removed (locked); such a row cannot be selected.
    pub blocked: Option<String>,
    /// Why the row is listed: merged (how), no remote branch, idle days, then what would be lost.
    pub tags: Vec<EvidenceTag>,
    /// Age of the newest commit, `3d ago`; empty when unknown.
    pub age: String,
}

/// How removing one worktree ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CleanupOutcome {
    Removed,
    /// Left alone: it changed after the review.
    Skipped,
    Failed,
}

/// One line of the finished cleanup: the code reads the outcome, the person reads `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanupResult {
    pub outcome: CleanupOutcome,
    /// Folder name of the worktree; empty when the whole run stopped.
    pub name: String,
    pub text: String,
}

/// What the dialog draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanupView {
    pub phase: CleanupPhase,
    /// The visible window of rows (the picking list, or the confirm list).
    pub rows: Vec<CleanupRowView>,
    /// Rows the current filter and search list (all selected rows while confirming).
    pub total: usize,
    pub offset: usize,
    pub selected: usize,
    pub safe: usize,
    /// Selected worktrees whose uncommitted changes would be discarded.
    pub discarding: usize,
    /// Ignored files the selected worktrees would take with them, as `worktree/path` lines.
    pub ignored: Vec<String>,
    pub scanning: bool,
    pub progress: String,
    pub results: Vec<CleanupResult>,
    pub filter: CleanupFilter,
    /// Rows per preset under the current search, in `CleanupFilter::ALL` order.
    pub counts: [usize; 5],
    pub query: String,
    /// The search field has the keyboard.
    pub searching: bool,
    pub newest_first: bool,
    /// Every selectable listed row is ticked (the header checkbox).
    pub all_selected: bool,
    /// Seconds since the last scan finished (`None` while the first one runs).
    pub scanned_secs_ago: Option<u64>,
}

#[derive(Clone, Debug)]
struct Candidate {
    path: PathBuf,
    root: PathBuf,
    repo: String,
    base: String,
    branch: Option<String>,
    evidence: Evidence,
    locked: bool,
    /// An agent, a chat turn or a busy shell works in the folder.
    in_use: bool,
    sleeping: bool,
    archived: bool,
    selected: bool,
}

impl Candidate {
    fn safe(&self) -> bool {
        !self.locked
            && !self.in_use
            && self.evidence.merged
            && self.evidence.dirty == 0
            && self.evidence.ahead.unwrap_or(0) == 0
            && !self.holds_ignored()
    }

    /// Ignored files of its own, or no way to tell.
    fn holds_ignored(&self) -> bool {
        self.evidence.ignored_unknown || !self.evidence.ignored.is_empty()
    }

    /// Uncommitted or unpushed work: deleting the worktree would lose it.
    fn changed(&self) -> bool {
        self.evidence.dirty > 0 || self.evidence.ahead.unwrap_or(0) > 0 || self.holds_ignored()
    }

    fn idle(&self, now: u64) -> bool {
        self.evidence
            .last_commit
            .is_some_and(|time| now.saturating_sub(time) >= IDLE_SECS)
    }

    fn in_filter(&self, filter: CleanupFilter, now: u64) -> bool {
        match filter {
            CleanupFilter::All => true,
            CleanupFilter::Merged => self.evidence.merged,
            CleanupFilter::Idle => self.idle(now),
            CleanupFilter::Clean => !self.changed(),
            CleanupFilter::Changed => self.changed(),
        }
    }

    fn name(&self) -> String {
        self.path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    }

    fn matches_query(&self, needle: &str) -> bool {
        needle.is_empty()
            || format!(
                "{} {} {}",
                self.name(),
                self.repo,
                self.branch.as_deref().unwrap_or_default()
            )
            .to_lowercase()
            .contains(needle)
    }
}

struct RemoveRun {
    job: Job<Vec<CleanupResult>>,
    progress: Arc<Mutex<String>>,
}

#[derive(Default)]
pub(crate) struct CleanupState {
    candidates: Vec<Candidate>,
    /// Position in the listed rows (`State::cleanup_listed`).
    cursor: usize,
    phase: CleanupPhase,
    run: Option<RemoveRun>,
    results: Vec<CleanupResult>,
    filter: CleanupFilter,
    query: String,
    searching: bool,
    newest_first: bool,
    /// Unix seconds the candidate list was last rebuilt from a finished scan.
    scanned_at: Option<u64>,
}

impl State {
    /// Candidate indexes the dialog lists: while picking, those passing the preset and the
    /// search, in the chosen order; while confirming, every selected one.
    fn cleanup_listed(&self) -> Vec<usize> {
        let cleanup = &self.ws.nav.cleanup;
        let now = lumen_core::timeutil::now_secs();
        let needle = cleanup.query.trim().to_lowercase();
        let mut listed: Vec<usize> = cleanup
            .candidates
            .iter()
            .enumerate()
            .filter(|(_, candidate)| {
                if cleanup.phase == CleanupPhase::Pick {
                    candidate.in_filter(cleanup.filter, now) && candidate.matches_query(&needle)
                } else {
                    candidate.selected
                }
            })
            .map(|(index, _)| index)
            .collect();
        if cleanup.newest_first {
            listed.reverse();
        }
        listed
    }

    /// The dialog as drawn; `None` while it is closed.
    pub fn cleanup_view(&self) -> Option<CleanupView> {
        if self.ws.nav.overlay != NavOverlay::Cleanup {
            return None;
        }
        let cleanup = &self.ws.nav.cleanup;
        let now = lumen_core::timeutil::now_secs();
        let confirming = cleanup.phase != CleanupPhase::Pick;
        let listed = self.cleanup_listed();
        let offset = cleanup.cursor.saturating_sub(CLEANUP_ROWS - 1);
        let rows = listed
            .iter()
            .enumerate()
            .skip(offset)
            .take(CLEANUP_ROWS)
            .map(|(position, index)| {
                let candidate = &cleanup.candidates[*index];
                CleanupRowView {
                    path: candidate.path.to_string_lossy().into_owned(),
                    name: candidate.name(),
                    branch: candidate.branch.clone().unwrap_or_default(),
                    project: candidate.repo.clone(),
                    selected: candidate.selected,
                    cursor: position == cleanup.cursor && !confirming,
                    safe: candidate.safe(),
                    blocked: candidate.locked.then(|| {
                        if candidate.in_use {
                            lumen_i18n::tr("cleanup.tag.in_use")
                        } else {
                            lumen_i18n::tr_source("Locked")
                        }
                    }),
                    tags: tags_for(candidate, now),
                    age: candidate
                        .evidence
                        .last_commit
                        .map(|time| age_label(now, time))
                        .unwrap_or_default(),
                }
            })
            .collect();
        let progress = cleanup
            .run
            .as_ref()
            .and_then(|run| run.progress.lock().ok().map(|text| text.clone()))
            .unwrap_or_default();
        let needle = cleanup.query.trim().to_lowercase();
        let mut counts = [0usize; 5];
        for candidate in &cleanup.candidates {
            if !candidate.matches_query(&needle) {
                continue;
            }
            for (slot, filter) in counts.iter_mut().zip(CleanupFilter::ALL) {
                if candidate.in_filter(filter, now) {
                    *slot += 1;
                }
            }
        }
        let selectable: Vec<&Candidate> = listed
            .iter()
            .map(|index| &cleanup.candidates[*index])
            .filter(|candidate| !candidate.locked)
            .collect();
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
            ignored: ignored_lines(&cleanup.candidates),
            scanning: self.ws.nav.list.scanning(),
            progress,
            results: cleanup.results.clone(),
            filter: cleanup.filter,
            counts,
            query: cleanup.query.clone(),
            searching: cleanup.searching,
            newest_first: cleanup.newest_first,
            all_selected: !selectable.is_empty() && selectable.iter().all(|c| c.selected),
            scanned_secs_ago: cleanup.scanned_at.map(|at| now.saturating_sub(at)),
        })
    }
}
