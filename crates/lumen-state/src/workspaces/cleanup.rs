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

impl std::fmt::Debug for CleanupState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CleanupState")
            .field("candidates", &self.candidates.len())
            .field("phase", &self.phase)
            .finish_non_exhaustive()
    }
}

/// `worktree/file` for every ignored file the ticked worktrees hold.
fn ignored_lines(candidates: &[Candidate]) -> Vec<String> {
    candidates
        .iter()
        .filter(|candidate| candidate.selected)
        .flat_map(|candidate| {
            let name = candidate.name();
            let unknown = candidate
                .evidence
                .ignored_unknown
                .then(|| crate::i18n::tr("git.ignored.unknown"));
            let prefix = name.clone();
            unknown
                .map(|text| format!("{name}: {text}"))
                .into_iter()
                .chain(
                    candidate
                        .evidence
                        .ignored
                        .iter()
                        .map(move |file| format!("{prefix}/{file}")),
                )
        })
        .collect()
}

/// `3d ago`, `2h ago`, `just now`.
pub(crate) fn age_label(now: u64, then: u64) -> String {
    let secs = now.saturating_sub(then);
    let (id, n) = match secs {
        0..=59 => return crate::i18n::tr("time.just_now"),
        60..=3599 => ("time.compact.minutes", secs / 60),
        3600..=86_399 => ("time.compact.hours", secs / 3600),
        86_400..=2_591_999 => ("time.compact.days", secs / 86_400),
        2_592_000..=31_535_999 => ("time.compact.months", secs / 2_592_000),
        _ => ("time.compact.years", secs / 31_536_000),
    };
    crate::i18n::tr_args(id, &[("n", crate::i18n::Arg::Str(&n.to_string()))])
}

/// What the worktree holds that git ignores, if anything.
fn ignored_tag(evidence: &Evidence) -> Option<EvidenceTag> {
    let text = if evidence.ignored_unknown {
        crate::i18n::tr("git.ignored.unknown")
    } else if evidence.ignored.is_empty() {
        return None;
    } else {
        crate::i18n::tr_args(
            "git.ignored.tag",
            &[("n", crate::i18n::Arg::Usize(evidence.ignored.len()))],
        )
    };
    Some(EvidenceTag {
        text,
        tone: EvidenceTone::Warn,
    })
}

fn tags_for(candidate: &Candidate, now: u64) -> Vec<EvidenceTag> {
    let evidence = &candidate.evidence;
    let tag = |text: String, tone| EvidenceTag { text, tone };
    let mut tags = Vec::new();
    if candidate.archived {
        tags.push(tag(
            crate::i18n::tr("cleanup.tag.archived"),
            EvidenceTone::Neutral,
        ));
    } else if candidate.sleeping {
        tags.push(tag(
            crate::i18n::tr("state.lane.sleeping"),
            EvidenceTone::Neutral,
        ));
    }
    // A seeded or older scan only knows `merged`: read it as a plain merge.
    let merge = if evidence.merged && evidence.merge == MergeKind::None {
        MergeKind::Ancestor
    } else {
        evidence.merge
    };
    match merge {
        MergeKind::None if evidence.no_commits => tags.push(tag(
            crate::i18n::tr("cleanup.tag.no_commits"),
            EvidenceTone::Neutral,
        )),
        MergeKind::Ancestor => tags.push(tag(
            crate::i18n::tr_args(
                "cleanup.tag.merged_into",
                &[("base", crate::i18n::Arg::Str(&candidate.base))],
            ),
            EvidenceTone::Good,
        )),
        MergeKind::Cherry => tags.push(tag(
            crate::i18n::tr_args(
                "cleanup.tag.rebased_into",
                &[("base", crate::i18n::Arg::Str(&candidate.base))],
            ),
            EvidenceTone::Good,
        )),
        MergeKind::Squash => tags.push(tag(
            crate::i18n::tr_args(
                "cleanup.tag.squashed_into",
                &[("base", crate::i18n::Arg::Str(&candidate.base))],
            ),
            EvidenceTone::Good,
        )),
        MergeKind::None => tags.push(tag(
            crate::i18n::tr("cleanup.tag.not_merged"),
            EvidenceTone::Neutral,
        )),
    }
    if evidence.remote == RemoteBranch::Missing {
        // Gone from the remote after a merge is routine; gone with local-only commits is a risk.
        tags.push(tag(
            crate::i18n::tr("cleanup.tag.no_remote"),
            if evidence.merged {
                EvidenceTone::Good
            } else {
                EvidenceTone::Warn
            },
        ));
    }
    if let Some(time) = evidence.last_commit
        && candidate.idle(now)
    {
        tags.push(tag(
            crate::i18n::tr_args(
                "cleanup.tag.idle_days",
                &[(
                    "n",
                    crate::i18n::Arg::Str(&(now.saturating_sub(time) / 86_400).to_string()),
                )],
            ),
            EvidenceTone::Neutral,
        ));
    }
    if evidence.dirty == 0 {
        tags.push(tag(
            crate::i18n::tr("cleanup.tag.clean"),
            EvidenceTone::Good,
        ));
    } else {
        tags.push(tag(
            crate::i18n::tr_args(
                "cleanup.tag.uncommitted",
                &[("n", crate::i18n::Arg::Str(&evidence.dirty.to_string()))],
            ),
            EvidenceTone::Warn,
        ));
    }
    tags.extend(ignored_tag(evidence));
    match (evidence.ahead, evidence.behind) {
        (Some(ahead), behind) => {
            if ahead > 0 {
                tags.push(tag(
                    crate::i18n::tr_args(
                        "cleanup.tag.unpushed",
                        &[("n", crate::i18n::Arg::Str(&ahead.to_string()))],
                    ),
                    EvidenceTone::Warn,
                ));
            }
            if let Some(behind) = behind.filter(|n| *n > 0) {
                tags.push(tag(
                    crate::i18n::tr_with("korean.git.behind", &[("n", &behind)]),
                    EvidenceTone::Neutral,
                ));
            }
        }
        (None, _) if !evidence.merged && evidence.remote != RemoteBranch::Missing => {
            tags.push(tag(
                crate::i18n::tr_source("No upstream"),
                EvidenceTone::Warn,
            ));
        }
        (None, _) => {}
    }
    tags
}

impl State {
    /// Candidates from the current scan, keeping the choices already made.
    fn build_cleanup_candidates(&self) -> Vec<Candidate> {
        let previous = &self.ws.nav.cleanup.candidates;
        let mut out = Vec::new();
        for repo in &self.ws.nav.list.repos {
            let repo_name = repo
                .root
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            for item in &repo.items {
                let path = &item.entry.path;
                if *path == repo.root || self.ws.cwd.starts_with(path) {
                    continue;
                }
                let key = path.to_string_lossy().into_owned();
                let in_use = self.workspace_in_use(path);
                let selected = previous
                    .iter()
                    .find(|old| old.path == *path)
                    .is_some_and(|old| old.selected);
                out.push(Candidate {
                    path: path.clone(),
                    root: repo.root.clone(),
                    repo: repo_name.clone(),
                    base: repo.base.clone(),
                    branch: item.entry.branch.clone(),
                    evidence: item.evidence.clone(),
                    locked: item.entry.locked || in_use,
                    in_use,
                    sleeping: self.ws.nav.list.prefs.sleeping.contains(&key),
                    archived: self.ws.nav.list.prefs.archived.contains(&key),
                    selected,
                });
            }
        }
        // Oldest activity first (likeliest abandoned); unknown ages last.
        out.sort_by(|a, b| {
            let age = |c: &Candidate| c.evidence.last_commit.unwrap_or(u64::MAX);
            age(a).cmp(&age(b)).then(a.path.cmp(&b.path))
        });
        out
    }

    /// Tick exactly the listed worktrees that are in `paths`; locked ones stay out.
    pub(super) fn cleanup_select_paths(&mut self, paths: &std::collections::BTreeSet<String>) {
        for candidate in &mut self.ws.nav.cleanup.candidates {
            candidate.selected =
                !candidate.locked && paths.contains(candidate.path.to_string_lossy().as_ref());
        }
    }

    pub fn open_cleanup(&mut self) {
        self.ws.nav.cleanup = CleanupState::default();
        self.ws.nav.cleanup.candidates = self.build_cleanup_candidates();
        self.ws.nav.overlay = NavOverlay::Cleanup;
        self.request_workspace_scan();
    }

    /// A scan landed while the dialog may be open: refresh its rows.
    pub(super) fn cleanup_refresh_candidates(&mut self) {
        self.prune_nav_marks();
        if self.ws.nav.overlay != NavOverlay::Cleanup
            || self.ws.nav.cleanup.phase != CleanupPhase::Pick
        {
            return;
        }
        self.ws.nav.cleanup.candidates = self.build_cleanup_candidates();
        self.ws.nav.cleanup.scanned_at = Some(lumen_core::timeutil::now_secs());
        let last = self.cleanup_listed().len().saturating_sub(1);
        self.ws.nav.cleanup.cursor = self.ws.nav.cleanup.cursor.min(last);
    }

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
                            crate::i18n::tr("cleanup.tag.in_use")
                        } else {
                            crate::i18n::tr_source("Locked")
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
            self.status = StatusMessage::info(crate::i18n::tr(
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
    fn workspace_in_use(&self, path: &std::path::Path) -> bool {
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
            self.status = StatusMessage::error(crate::i18n::tr("cleanup.msg.now_in_use"));
            return;
        }
        let jobs: Vec<Candidate> = cleanup
            .candidates
            .iter()
            .filter(|candidate| candidate.selected)
            .cloned()
            .collect();
        let progress = Arc::new(Mutex::new(crate::i18n::tr("state_fix.cleanup.starting")));
        let worker_progress = Arc::clone(&progress);
        cleanup.phase = CleanupPhase::Removing;
        let data_dir = self.host.data_dir.clone();
        cleanup.run = Some(RemoveRun {
            job: Job::spawn(crate::i18n::inherit(move || {
                remove_worker(&data_dir, &jobs, &worker_progress)
            })),
            progress,
        });
    }

    pub(super) fn poll_cleanup(&mut self) -> bool {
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
                    StatusMessage::success(crate::i18n::tr_args(
                        "a11y_i18n.plural.state.msg.removed_arg0_workspaces",
                        &[(
                            "arg0",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&(results.len()))),
                        )],
                    ))
                } else {
                    StatusMessage::error(crate::i18n::tr_args(
                        "a11y_i18n.plural.state.msg.failed_workspaces_could_not_be_removed",
                        &[(
                            "failed",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&failed)),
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
                    text: crate::i18n::tr("korean.msg.failed_the_removal_stopped_unexpectedly"),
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

    pub(super) fn cleanup_pending(&self) -> bool {
        self.ws.nav.cleanup.run.is_some()
    }

    /// Keys while the dialog is open; always consumed.
    pub(super) fn cleanup_key(&mut self, key: &KeyInput) {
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

/// Worker half: remove each confirmed worktree and report one line per worktree.
fn remove_worker(
    data_dir: &std::path::Path,
    jobs: &[Candidate],
    progress: &Mutex<String>,
) -> Vec<CleanupResult> {
    let mut results = Vec::new();
    for (index, candidate) in jobs.iter().enumerate() {
        let name = candidate
            .path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        if let Ok(mut slot) = progress.lock() {
            *slot = crate::i18n::tr_with(
                "korean.msg.removing_of",
                &[
                    ("name", &name),
                    ("a1", &(index + 1)),
                    ("count", &jobs.len()),
                ],
            );
        }
        // The scan may be minutes old: read the worktree again and refuse to delete work that
        // appeared since the review (new uncommitted files, new unpushed commits).
        let fresh = worktree_scan::evidence(&candidate.path, &candidate.base);
        let new_dirty = fresh.dirty.saturating_sub(candidate.evidence.dirty);
        let new_ahead = fresh
            .ahead
            .unwrap_or(0)
            .saturating_sub(candidate.evidence.ahead.unwrap_or(0));
        if new_dirty > 0 || new_ahead > 0 {
            results.push(CleanupResult {
                outcome: CleanupOutcome::Skipped,
                text: crate::i18n::tr_with(
                    "korean.msg.skipped_it_changed_after_the_review_unco",
                    &[
                        ("name", &name),
                        ("new_dirty", &new_dirty),
                        ("new_ahead", &new_ahead),
                    ],
                ),
                name,
            });
            continue;
        }
        // Nor files git ignores that the review did not list.
        let unreviewed = (fresh.ignored_unknown && !candidate.evidence.ignored_unknown)
            || fresh
                .ignored
                .iter()
                .any(|file| !candidate.evidence.ignored.contains(file));
        if unreviewed {
            results.push(CleanupResult {
                outcome: CleanupOutcome::Skipped,
                text: crate::i18n::tr_with("git.ignored.skipped", &[("name", &name)]),
                name,
            });
            continue;
        }
        // A worktree with uncommitted changes needs `--force`: the confirmation said so.
        let force = candidate.evidence.dirty > 0;
        let outcome =
            lumen_workspace::repo_config::run_archive(data_dir, &candidate.root, &candidate.path)
                .and_then(|()| {
                    worktree_scan::remove(
                        &candidate.root,
                        &candidate.path,
                        candidate.branch.as_deref(),
                        force,
                    )
                    .map_err(|err| err.to_string())
                });
        results.push(match outcome {
            Ok(()) => CleanupResult {
                outcome: CleanupOutcome::Removed,
                text: crate::i18n::tr_with("state_fix.cleanup.removed", &[("name", &name)]),
                name,
            },
            Err(reason) => CleanupResult {
                outcome: CleanupOutcome::Failed,
                text: crate::i18n::tr_with(
                    "state_fix.cleanup.failed",
                    &[
                        ("name", &name),
                        ("reason", &crate::error_text::localize(&reason)),
                    ],
                ),
                name,
            },
        });
    }
    results
}
