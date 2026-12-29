//! Opening a diff, reloading it, switching layout, walking the changes and staging, unstaging or
//! discarding one hunk. Reads run on a worker thread; the rows are laid out when they arrive.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use lumen_core::jobs::{Job, JobPoll};
use lumen_input::KeyInput;

use super::{
    CompareText, DiffJob, DiffLayout, DiffLoad, DiffSource, DiffView, LINE_H, ParsedDiff,
    TARGET_LINE_H, parse_diff,
};
use crate::State;
use crate::git::GitError;
use crate::git::conflict::{ConflictChoice, ConflictError, ConflictLoad, ConflictView};
use crate::git::scm::ops::{Effect, ScmOp, Step, StepKind};
use crate::git::scm::read::git_line;
use crate::git::scm::{ChangeScope, ScmArea, ScmBusy, ScmConfirm, ScmEntry};
use crate::status::StatusMessage;
use crate::types::FocusArea;

fn diff_args(
    source: &DiffSource,
    path: &str,
    old_path: Option<&str>,
    full_file: bool,
    ignore_ws: bool,
) -> Vec<String> {
    let context = if full_file { "-U999999" } else { "-U3" };
    let mut args: Vec<String> = ["diff", "--no-color", "--no-ext-diff", context]
        .iter()
        .map(|a| (*a).to_owned())
        .collect();
    if let DiffSource::Commit(id) = source {
        args = [
            "diff-tree",
            "-p",
            "--no-commit-id",
            "--root",
            "-M",
            "-m",
            "--first-parent",
            "--no-color",
            "--no-ext-diff",
            context,
        ]
        .iter()
        .map(|a| (*a).to_owned())
        .collect();
        args.push(id.clone());
    }
    match source {
        DiffSource::Unstaged => {}
        DiffSource::Staged => args.extend(["--cached".to_owned(), "-M".to_owned()]),
        DiffSource::Branch(base) => args.extend(["-M".to_owned(), format!("{base}...HEAD")]),
        DiffSource::Range { from, to } => {
            args.extend(["-M".to_owned(), from.clone(), to.clone()]);
        }
        DiffSource::Untracked
        | DiffSource::Commit(_)
        | DiffSource::Compare(_)
        | DiffSource::Turn(_)
        | DiffSource::All(_) => {}
    }
    if ignore_ws {
        args.push("-w".to_owned());
    }
    args.push("--".to_owned());
    args.extend(old_path.map(str::to_owned));
    args.push(path.to_owned());
    args
}

/// Read one file's diff. `git diff --no-index` exits 1 when the files differ, which is the
/// normal result for a file git does not track.
pub(super) fn read_diff(
    root: &Path,
    source: &DiffSource,
    path: &str,
    old_path: Option<&str>,
    full_file: bool,
    ignore_ws: bool,
    timeout: Duration,
) -> Result<String, GitError> {
    if let DiffSource::Compare(text) | DiffSource::Turn(text) = source {
        let context = if full_file { usize::MAX / 4 } else { 3 };
        return Ok(super::unified_diff(path, &text.disk, &text.buffer, context));
    }
    if *source != DiffSource::Untracked {
        let args = diff_args(source, path, old_path, full_file, ignore_ws);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        return crate::git::scm::git_text(root, &refs, timeout);
    }
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let context = if full_file { "-U999999" } else { "-U3" };
    let line = git_line(&[
        "diff",
        "--no-index",
        "--no-color",
        "--no-ext-diff",
        context,
        "--",
        null,
        path,
    ]);
    let (code, stdout, stderr) =
        crate::git::run_posix_bounded(root, &line, timeout).map_err(GitError::Shell)?;
    match code {
        Some(0 | 1) => Ok(stdout),
        _ => Err(GitError::Command(if stderr.trim().is_empty() {
            crate::i18n::tr("korean.msg.git_diff_failed")
        } else {
            stderr.trim().to_owned()
        })),
    }
}

impl State {
    /// The diff open in the Source Control tab.
    pub fn diff(&self) -> Option<&DiffView> {
        self.scm.diff.as_ref()
    }

    /// The conflict view open in the Source Control tab.
    pub fn conflict(&self) -> Option<&ConflictView> {
        self.scm.conflict.as_ref()
    }

    /// Open the markers-aware conflict view of `path`.
    pub(crate) fn open_conflict(&mut self, path: &str) {
        self.scm.menu = None;
        self.scm.confirm = None;
        self.scm.diff = None;
        self.scm.conflict = Some(ConflictView::new(path));
        if self.editor_in_centre() {
            self.show_diff_centre();
        } else {
            self.reveal_inspector();
        }
        self.set_focus(FocusArea::Viewer);
        self.reload_conflict();
    }

    /// Read the open conflict file again.
    pub(crate) fn reload_conflict(&mut self) {
        if self.scm.pinned {
            return;
        }
        let root = self.scm_root();
        let Some(view) = self.scm.conflict.as_mut() else {
            return;
        };
        let path = root.join(&view.path);
        view.load = ConflictLoad::Loading;
        view.job = Some(crate::git::conflict::ConflictJob {
            job: Job::spawn(crate::i18n::inherit(move || {
                std::fs::read_to_string(&path)
                    .map_err(|e| ConflictError::Read(path.clone(), e.to_string()))
                    .map(|content| super::super::conflict::parse_conflict_markers(&content))
            })),
        });
    }

    pub fn close_conflict(&mut self) {
        self.scm.conflict = None;
    }

    /// Paths of every conflicted file of the repository, in list order.
    pub fn conflict_paths(&self) -> Vec<String> {
        self.scm_snapshot()
            .map(|snapshot| {
                snapshot
                    .entries
                    .iter()
                    .filter(|entry| entry.area == ScmArea::Conflicts)
                    .map(|entry| entry.path.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Move the conflict view to the next (`forward`) or previous conflicted file.
    pub fn conflict_step(&mut self, forward: bool) {
        let Some(current) = self.scm.conflict.as_ref().map(|view| view.path.clone()) else {
            return;
        };
        let list = self.conflict_paths();
        if list.len() < 2 {
            return;
        }
        let index = list.iter().position(|path| *path == current).unwrap_or(0);
        let next = if forward {
            (index + 1) % list.len()
        } else {
            (index + list.len() - 1) % list.len()
        };
        self.open_conflict(&list[next]);
    }

    /// Accept `choice` for one conflict block; when the last block goes the file is staged.
    pub fn conflict_accept(&mut self, block: usize, choice: ConflictChoice) {
        let Some(view) = self.scm.conflict.as_ref() else {
            return;
        };
        if view.resolving || view.load != ConflictLoad::Ready {
            return;
        }
        let path = self.scm_root().join(&view.path);
        let rel = view.path.clone();
        let seen = view.blocks.get(block).cloned();
        if let Some(view) = self.scm.conflict.as_mut() {
            view.resolving = true;
        }
        self.spawn_task(
            crate::i18n::tr_with("korean.msg.resolve_conflict_in", &[("rel", &rel)]),
            move || ConflictView::resolve(&path, block, choice, seen.as_ref()),
            move |s, result| {
                if let Some(view) = s.scm.conflict.as_mut() {
                    view.resolving = false;
                }
                match result {
                    Err(err) => {
                        let message = err.to_string();
                        if let Some(view) = s.scm.conflict.as_mut() {
                            view.load = ConflictLoad::Failed(message.clone());
                        }
                        s.status = StatusMessage::error(message.clone());
                        s.scm.notice = Some(crate::git::scm::ScmNotice {
                            kind: crate::git::scm::NoticeKind::Error,
                            text: message,
                        });
                        if matches!(err, ConflictError::Gone) {
                            s.reload_conflict();
                        }
                    }
                    Ok(parsed) => {
                        let resolved = parsed.blocks.is_empty();
                        if let Some(view) = s.scm.conflict.as_mut() {
                            view.install(parsed);
                            view.load = if resolved {
                                ConflictLoad::Resolved
                            } else {
                                ConflictLoad::Ready
                            };
                        }
                        if resolved {
                            s.scm_stage(&rel);
                            s.status = StatusMessage::success(crate::i18n::tr_args(
                                "state.msg.resolved_rel_and_staged_it",
                                &[(
                                    "rel",
                                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&rel)),
                                )],
                            ));
                        } else {
                            s.status = StatusMessage::info(crate::i18n::tr_args(
                                "state.msg.resolved_one_conflict_in_rel",
                                &[(
                                    "rel",
                                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&rel)),
                                )],
                            ));
                        }
                    }
                }
            },
        );
    }

    /// Stage the file of the open conflict view.
    pub fn conflict_stage_file(&mut self) {
        let Some(path) = self.scm.conflict.as_ref().map(|v| v.path.clone()) else {
            return;
        };
        self.scm_stage(&path);
        if let Some(view) = self.scm.conflict.as_mut() {
            view.load = ConflictLoad::Resolved;
        }
        self.status = StatusMessage::success(crate::i18n::tr_args(
            "state.msg.staged_path",
            &[(
                "path",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
            )],
        ));
    }

    /// Open the diff of a panel row. Conflicts open the markers-aware conflict view.
    pub fn scm_open_entry(&mut self, entry: &ScmEntry) {
        if entry.area == ScmArea::Conflicts {
            self.open_conflict(&entry.path);
            return;
        }
        if entry.area == ScmArea::Branch && *self.scm_scope() == ChangeScope::LastTurn {
            match self.last_changed_turn().map(|turn| turn.id) {
                Some(turn_id) => {
                    self.open_turn_diff(turn_id, &entry.path);
                }
                None => {
                    self.status = StatusMessage::info(crate::i18n::tr("git.scope.no_turn_diff"))
                }
            }
            return;
        }
        let source = match entry.area {
            ScmArea::Staged => DiffSource::Staged,
            ScmArea::Untracked => DiffSource::Untracked,
            ScmArea::Branch => self.scm_scope_diff_source().unwrap_or_else(|| {
                DiffSource::Branch(
                    self.scm
                        .compare
                        .as_ref()
                        .map(|c| c.base.clone())
                        .unwrap_or_default(),
                )
            }),
            _ => DiffSource::Unstaged,
        };
        self.open_diff_for(&entry.path, entry.old_path.as_deref(), source, None);
    }

    /// The diff of one file as checkpoint turn `turn_id` changed it; it outlives a commit.
    pub(crate) fn open_turn_diff(&mut self, turn_id: u64, path: &str) -> bool {
        let Some((before, after)) = self.turn_file_texts(turn_id, path) else {
            self.status = StatusMessage::info(crate::i18n::tr("git.scope.no_turn_diff"));
            return false;
        };
        let text = CompareText {
            disk: before,
            buffer: after,
        };
        self.open_diff_for(path, None, DiffSource::Turn(Arc::new(text)), None);
        true
    }

    /// Open the diff of `path` (a note's `reveal` brings that note into view).
    pub(crate) fn open_diff_for(
        &mut self,
        path: &str,
        old_path: Option<&str>,
        source: DiffSource,
        reveal: Option<u64>,
    ) {
        self.scm.menu = None;
        self.scm.confirm = None;
        let layout = self
            .scm
            .diff
            .as_ref()
            .map_or_else(|| self.default_diff_layout(), |d| d.layout);
        let ignore_ws = self.scm.diff.as_ref().is_some_and(|d| d.ignore_ws);
        let author_filter = self
            .scm
            .diff
            .as_ref()
            .map(|d| d.author_filter)
            .unwrap_or_default();
        let mut view = DiffView::new(path, old_path, source, layout);
        view.author_filter = author_filter;
        view.wrap = self.app.settings_ui.prefs.diff_wrap_lines;
        view.full_file = self.app.settings_ui.prefs.diff_collapse_unchanged
            && !matches!(view.source, DiffSource::All(_));
        view.ignore_ws = ignore_ws;
        view.reveal_note = reveal;
        self.scm.conflict = None;
        self.scm.diff = Some(view);
        if self.editor_in_centre() {
            self.show_diff_centre();
        } else {
            self.reveal_inspector();
        }
        self.set_focus(FocusArea::Viewer);
        self.reload_diff();
    }

    /// Read the open diff again (after a change to its file); the rows stay until it arrives.
    pub(crate) fn reload_diff(&mut self) {
        let root = self.scm_root();
        let timeout = self.ws.shell_timeout;
        let tracker = self.authorship_tracker();
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        if self.scm.pinned {
            return;
        }
        let (source, path, old, full_file, ignore_ws) = (
            diff.source.clone(),
            diff.path.clone(),
            diff.old_path.clone(),
            diff.full_file,
            diff.ignore_ws,
        );
        diff.job = Some(DiffJob {
            job: Job::spawn(crate::i18n::inherit(move || {
                let mut parsed = if let DiffSource::All(scope) = &source {
                    super::all::read_all(&root, scope, ignore_ws, timeout)?
                } else {
                    parse_diff(read_diff(
                        &root,
                        &source,
                        &path,
                        old.as_deref(),
                        full_file,
                        ignore_ws,
                        timeout,
                    )?)
                };
                if let Some(tracker) = tracker {
                    crate::authorship::annotate(
                        &tracker,
                        &root,
                        &source,
                        &path,
                        old.as_deref(),
                        timeout,
                        &mut parsed,
                    );
                }
                Ok(parsed)
            })),
        });
    }

    /// Lay the open diff's rows out again (layout, notes or draft changed).
    /// The code row height `diff` needs where it is shown now.
    fn diff_line_h(&self, diff: &DiffView) -> f32 {
        if self.dock().is_split() && !matches!(diff.source, DiffSource::All(_)) {
            TARGET_LINE_H
        } else {
            LINE_H
        }
    }

    pub(crate) fn diff_rebuild(&mut self) {
        let Some(line_h) = self.scm.diff.as_ref().map(|diff| self.diff_line_h(diff)) else {
            return;
        };
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        diff.line_h = line_h;
        let editing = diff.draft.and_then(|d| d.edit);
        let notes: Vec<_> = self
            .scm
            .notes
            .for_path(&diff.path)
            .into_iter()
            .filter(|n| Some(n.id) != editing)
            .collect();
        diff.rebuild(&notes);
    }

    /// The notes of the open diff in row order; the one being edited is left out.
    pub fn diff_notes(&self) -> Vec<&crate::git::ReviewNote> {
        let Some(diff) = self.scm.diff.as_ref() else {
            return Vec::new();
        };
        let editing = diff.draft.and_then(|d| d.edit);
        self.scm
            .notes
            .for_path(&diff.path)
            .into_iter()
            .filter(|n| Some(n.id) != editing)
            .collect()
    }

    /// Scroll the note card being typed into view.
    pub(crate) fn diff_reveal_draft(&mut self) {
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        let Some(row) = diff.rows.iter().position(|r| *r == super::DiffRow::Draft) else {
            return;
        };
        let top = diff.row_top(row);
        let bottom = top + super::DRAFT_H;
        let window = diff.view_h.get().max(LINE_H * 8.0);
        if top < diff.scroll || bottom > diff.scroll + window {
            diff.scroll = (bottom - window + LINE_H).max(0.0);
            diff.scroll_by(0.0);
        }
    }

    /// Poll the diff and conflict reads from `tick`, re-wrapping when the column width changed.
    /// `true` when rows changed.
    pub(crate) fn poll_diff(&mut self) -> bool {
        let mut changed = self.poll_diff_wrap();
        changed |= self.poll_diff_job();
        changed |= self.poll_conflict_job();
        changed
    }

    fn poll_diff_wrap(&mut self) -> bool {
        let Some(diff) = self.scm.diff.as_ref() else {
            return false;
        };
        let cols = diff.active_cols();
        let rewrap = diff.wrap && cols != 0 && cols != diff.layout_cols;
        let resized = self.diff_line_h(diff) != diff.line_h;
        if !rewrap && !resized && !diff.layout_stale() {
            return false;
        }
        self.diff_rebuild();
        true
    }

    fn poll_diff_job(&mut self) -> bool {
        let Some(diff) = self.scm.diff.as_mut() else {
            return false;
        };
        let Some(running) = diff.job.take() else {
            return false;
        };
        match running.job.poll() {
            JobPoll::Pending => {
                diff.job = Some(running);
                false
            }
            JobPoll::Lost => {
                diff.load = DiffLoad::Failed(crate::i18n::tr(
                    "korean.msg.the_git_read_stopped_unexpectedly",
                ));
                true
            }
            JobPoll::Done(result) => {
                self.apply_diff(result);
                true
            }
        }
    }

    fn poll_conflict_job(&mut self) -> bool {
        let Some(view) = self.scm.conflict.as_mut() else {
            return false;
        };
        let Some(running) = view.job.take() else {
            return false;
        };
        match running.job.poll() {
            JobPoll::Pending => {
                view.job = Some(running);
                false
            }
            JobPoll::Lost => {
                view.load = ConflictLoad::Failed(crate::i18n::tr(
                    "korean.msg.the_file_read_stopped_unexpectedly",
                ));
                true
            }
            JobPoll::Done(result) => {
                match result {
                    Ok(parsed) => {
                        view.install(parsed);
                        view.load = ConflictLoad::Ready;
                    }
                    Err(err) => {
                        view.load =
                            ConflictLoad::Failed(crate::error_text::localize(&err.to_string()))
                    }
                }
                true
            }
        }
    }

    fn apply_diff(&mut self, result: Result<ParsedDiff, GitError>) {
        let image_path = self.scm.diff.as_ref().map(|diff| diff.path.clone());
        let image_diff = image_path.as_deref().and_then(|path| {
            let lower = path.to_ascii_lowercase();
            let is_image = lower.ends_with(".png")
                || lower.ends_with(".jpg")
                || lower.ends_with(".jpeg")
                || lower.ends_with(".gif")
                || lower.ends_with(".webp");
            is_image.then(|| self.load_image_diff(path))
        });
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        match result {
            Err(err) => diff.load = DiffLoad::Failed(crate::error_text::localize(&err.to_string())),
            Ok(parsed) => {
                diff.summary = parsed.summary;
                diff.header = parsed.header;
                diff.raw = parsed.raw;
                diff.lines = parsed.lines;
                diff.hunks = parsed.hunks;
                diff.truncated = parsed.truncated;
                diff.files = parsed.files;
                diff.authors = parsed.authors;
                if diff.authors.is_empty() {
                    diff.author_filter = crate::authorship::AuthorFilter::All;
                }
                diff.image = if parsed.binary { image_diff } else { None };
                diff.load = if parsed.binary {
                    DiffLoad::Binary
                } else if diff.hunks.is_empty() && diff.files.is_empty() {
                    DiffLoad::Empty
                } else {
                    DiffLoad::Ready
                };
                // A line the draft or the selection pointed at may have moved.
                if diff.draft.is_some_and(|d| d.line >= diff.lines.len()) {
                    diff.draft = None;
                }
                diff.selected = diff.selected.filter(|l| *l < diff.lines.len());
            }
        }
        self.diff_rebuild();
    }

    /// Load before (HEAD) and after (working tree) image pixels for a binary image diff.
    fn load_image_diff(&self, path: &str) -> super::ImageDiff {
        let root = self.ws.cwd.clone();
        let after_bytes = std::fs::read(root.join(path)).ok();
        let before_bytes = lumen_workspace::worktree_scan::head_file_bytes(&root, path);
        match lumen_editor::image_compare::decode_pair(
            before_bytes.as_deref(),
            after_bytes.as_deref(),
        ) {
            Ok((before, after)) => super::ImageDiff {
                mode: lumen_editor::image_compare::CompareMode::SideBySide,
                before,
                after,
                error: None,
            },
            Err(err) => super::ImageDiff {
                mode: lumen_editor::image_compare::CompareMode::SideBySide,
                before: None,
                after: None,
                error: Some(crate::error_text::localize(&err.to_string())),
            },
        }
    }

    /// Step the onion opacity by `delta` (clamped to 16..=240).
    pub fn diff_image_step_onion(&mut self, delta: i32) {
        if let Some(image) = self.scm.diff.as_mut().and_then(|diff| diff.image.as_mut()) {
            let current = match image.mode {
                lumen_editor::image_compare::CompareMode::Onion(alpha) => i32::from(alpha),
                _ => 128,
            };
            let next = (current + delta).clamp(16, 240) as u8;
            image.mode = lumen_editor::image_compare::CompareMode::Onion(next);
            self.mark_dirty();
        }
    }

    /// Step the swipe split by `delta` (clamped to 8..=247).
    pub fn diff_image_step_swipe(&mut self, delta: i32) {
        if let Some(image) = self.scm.diff.as_mut().and_then(|diff| diff.image.as_mut()) {
            let current = match image.mode {
                lumen_editor::image_compare::CompareMode::Swipe(position) => i32::from(position),
                _ => 128,
            };
            let next = (current + delta).clamp(8, 247) as u8;
            image.mode = lumen_editor::image_compare::CompareMode::Swipe(next);
            self.mark_dirty();
        }
    }

    /// Show the before and after images next to each other.
    pub fn diff_image_set_side_by_side(&mut self) {
        if let Some(image) = self.scm.diff.as_mut().and_then(|diff| diff.image.as_mut()) {
            image.mode = lumen_editor::image_compare::CompareMode::SideBySide;
            self.mark_dirty();
        }
    }

    /// Set the onion skin opacity (0..=255) on an open image diff.
    pub fn diff_image_set_onion(&mut self, alpha: u8) {
        if let Some(image) = self.scm.diff.as_mut().and_then(|diff| diff.image.as_mut()) {
            image.mode = lumen_editor::image_compare::CompareMode::Onion(alpha);
            self.mark_dirty();
        }
    }

    /// Set the swipe split position (0..=255) on an open image diff.
    pub fn diff_image_set_swipe(&mut self, position: u8) {
        if let Some(image) = self.scm.diff.as_mut().and_then(|diff| diff.image.as_mut()) {
            image.mode = lumen_editor::image_compare::CompareMode::Swipe(position);
            self.mark_dirty();
        }
    }

    /// The composed image for the open image diff, if any.
    #[must_use]
    pub fn diff_image_composed(&self) -> Option<lumen_editor::image_decode::DecodedImage> {
        let image = self.scm.diff.as_ref()?.image.as_ref()?;
        lumen_editor::image_compare::compose(
            image.before.as_ref(),
            image.after.as_ref(),
            image.mode,
        )
    }

    pub fn close_diff(&mut self) {
        self.scm.diff = None;
        self.scm.confirm = None;
        if self.scm_field_focused() == Some(crate::git::scm::ScmField::Note) {
            self.composer.fields.kb_focus = None;
        }
    }

    pub fn diff_set_layout(&mut self, layout: DiffLayout) {
        if let Some(diff) = self.scm.diff.as_mut()
            && diff.layout != layout
        {
            // Keep the same place in the file: the first line of the top row.
            let anchor = diff
                .window(diff.scroll, LINE_H)
                .next()
                .and_then(|row| diff.rows.get(row).copied());
            diff.layout = layout;
            self.diff_rebuild();
            self.diff_restore_place(anchor);
        }
    }

    fn diff_restore_place(&mut self, anchor: Option<super::DiffRow>) {
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        let line = match anchor {
            Some(super::DiffRow::Line(i)) => Some(i),
            Some(super::DiffRow::Pair(a, b)) => a.or(b),
            _ => None,
        };
        let row = line.and_then(|line| {
            diff.rows.iter().position(|r| match r {
                super::DiffRow::Line(i) => *i == line,
                super::DiffRow::Pair(a, b) => *a == Some(line) || *b == Some(line),
                _ => false,
            })
        });
        diff.scroll = row.map_or(0.0, |row| diff.row_top(row));
        diff.scroll_by(0.0);
    }

    pub fn diff_toggle_layout(&mut self) {
        let next = match self.scm.diff.as_ref().map(|d| d.layout) {
            Some(DiffLayout::Split) => DiffLayout::Inline,
            _ => DiffLayout::Split,
        };
        self.diff_set_layout(next);
    }

    /// Wrap or cut long code lines.
    pub fn diff_toggle_wrap(&mut self) {
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        diff.wrap = !diff.wrap;
        self.diff_rebuild();
    }

    /// Show the whole file (with folded unchanged regions) or hunks with three lines of context.
    pub fn diff_toggle_full_file(&mut self) {
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        diff.full_file = !diff.full_file;
        diff.expanded.clear();
        self.reload_diff();
    }

    /// Hide or show changes that only touch whitespace.
    pub fn diff_toggle_ignore_whitespace(&mut self) {
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        diff.ignore_ws = !diff.ignore_ws;
        diff.expanded.clear();
        diff.selected = None;
        diff.draft = None;
        self.reload_diff();
    }

    /// Replace the open file diff with the diff of every file of the same source.
    pub fn diff_show_all(&mut self) {
        let scope = match self.scm.diff.as_ref().map(|d| &d.source) {
            Some(DiffSource::All(_) | DiffSource::Compare(_) | DiffSource::Turn(_)) => return,
            Some(DiffSource::Untracked) | None => DiffSource::Unstaged,
            Some(source) => source.clone(),
        };
        self.open_diff_for("", None, DiffSource::All(Box::new(scope)), None);
    }

    /// Open the single-file diff of a heading of the combined diff.
    pub fn diff_open_file_of_all(&mut self, index: usize) {
        let Some(diff) = self.scm.diff.as_ref() else {
            return;
        };
        let (DiffSource::All(scope), Some(file)) = (&diff.source, diff.files.get(index)) else {
            return;
        };
        let source = if file.untracked {
            DiffSource::Untracked
        } else {
            (**scope).clone()
        };
        let path = file.path.clone();
        self.open_diff_for(&path, None, source, None);
    }

    /// Expand a folded run of unchanged lines.
    pub fn diff_expand_fold(&mut self, start: usize) {
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        diff.expand_fold(start);
        self.diff_rebuild();
    }

    /// Jump to the next or previous change of the open diff.
    pub fn diff_go_to_change(&mut self, forward: bool) {
        if let Some(diff) = self.scm.diff.as_mut() {
            diff.go_to_change(forward);
        }
    }

    /// Remember the line a click landed on (Cmd+Shift+A notes it).
    pub fn diff_select_line(&mut self, line: usize) {
        if let Some(diff) = self.scm.diff.as_mut() {
            diff.selected = Some(line);
        }
        self.set_focus(FocusArea::Viewer);
    }

    // ---- hunk and file actions ---------------------------------------------------------------

    fn hunk_patch(&self, hunk: usize) -> Option<String> {
        let diff = self.scm.diff.as_ref()?;
        if !diff.hunk_actions_allowed() {
            return None;
        }
        let range = diff.hunks.get(hunk)?.raw.clone();
        let mut patch = diff.header.clone();
        patch.push_str(diff.raw.get(range)?);
        if !patch.ends_with('\n') {
            patch.push('\n');
        }
        Some(patch)
    }

    /// The lines of `hunk` without its `@@` line, whose numbers move with edits above it.
    fn hunk_lines(&self, hunk: usize) -> Option<String> {
        let patch = self.hunk_patch(hunk)?;
        let body = &patch[patch.find("\n@@ ")? + 1..];
        Some(body.split_once('\n')?.1.to_owned())
    }

    /// Where the hunk a confirmation was asked about sits now; `None` when it is gone, changed
    /// or cannot be told from another.
    fn find_asked_hunk(&self, asked: usize) -> Option<usize> {
        let seen = self.scm.confirm_seen.hunk.as_ref()?;
        if self.hunk_lines(asked).as_ref() == Some(seen) {
            return Some(asked);
        }
        let count = self.scm.diff.as_ref()?.hunks.len();
        let mut same = (0..count).filter(|i| self.hunk_lines(*i).as_ref() == Some(seen));
        let found = same.next()?;
        same.next().is_none().then_some(found)
    }

    fn apply_hunk(&mut self, hunk: usize, args: &[&str], busy_label: &str, done: &str) {
        let Some(patch) = self.hunk_patch(hunk) else {
            self.status = StatusMessage::error(crate::i18n::tr(
                "state.msg.this_diff_cannot_be_applied_hunk_by_hunk",
            ));
            return;
        };
        let step = Step {
            label: "Apply hunk",
            kind: StepKind::Apply {
                args: args.iter().map(|a| (*a).to_owned()).collect(),
                patch,
            },
        };
        let op = ScmOp {
            busy: ScmBusy::Stage,
            label: busy_label.to_owned(),
            steps: vec![step],
            timeout: self.ws.shell_timeout,
            done: done.to_owned(),
            effect: Effect::ReloadDiff,
        };
        self.scm_queue(op);
    }

    /// Stage one hunk of the working-tree diff (`git apply --cached`).
    pub fn diff_stage_hunk(&mut self, hunk: usize) {
        if self.scm.diff.as_ref().map(|d| &d.source) != Some(&DiffSource::Unstaged) {
            return;
        }
        self.apply_hunk(
            hunk,
            &["--cached", "--recount", "--whitespace=nowarn"],
            "git apply --cached",
            "Staged the hunk",
        );
    }

    /// Unstage one hunk of the staged diff (`git apply --cached -R`).
    pub fn diff_unstage_hunk(&mut self, hunk: usize) {
        if self.scm.diff.as_ref().map(|d| &d.source) != Some(&DiffSource::Staged) {
            return;
        }
        self.apply_hunk(
            hunk,
            &["--cached", "-R", "--recount", "--whitespace=nowarn"],
            "git apply --cached -R",
            &crate::i18n::tr("korean.msg.unstaged_the_hunk"),
        );
    }

    /// Ask before throwing one hunk of the working tree away.
    pub fn diff_request_discard_hunk(&mut self, hunk: usize) {
        if self.scm.diff.as_ref().map(|d| &d.source) == Some(&DiffSource::Unstaged) {
            self.scm.confirm_seen.hunk = self.hunk_lines(hunk);
            self.scm.confirm = Some(ScmConfirm::DiscardHunk { hunk });
        }
    }

    /// Discard one hunk of the working tree (`git apply -R`), after the confirmation.
    pub(crate) fn discard_hunk(&mut self, hunk: usize) {
        let Some(hunk) = self.find_asked_hunk(hunk) else {
            self.status = StatusMessage::error(crate::i18n::tr("git.depth.changed_since_confirm"));
            return;
        };
        self.apply_hunk(
            hunk,
            &["-R", "--recount", "--whitespace=nowarn"],
            "git apply -R",
            &crate::i18n::tr("korean.msg.discarded_the_hunk"),
        );
    }

    /// Stage or unstage the whole file of the open diff.
    pub fn diff_toggle_stage_file(&mut self) {
        let Some(diff) = self.scm.diff.as_ref() else {
            return;
        };
        let (path, old, source) = (
            diff.path.clone(),
            diff.old_path.clone(),
            diff.source.clone(),
        );
        match source {
            DiffSource::Staged => self.scm_unstage(&path, old.as_deref()),
            DiffSource::Unstaged | DiffSource::Untracked => self.scm_stage(&path),
            DiffSource::Branch(_)
            | DiffSource::Commit(_)
            | DiffSource::Range { .. }
            | DiffSource::Compare(_)
            | DiffSource::Turn(_)
            | DiffSource::All(_) => {}
        }
        self.scm_after_file_op();
    }

    fn scm_after_file_op(&mut self) {
        // The file moved to another area: the diff of the old area is gone with the next read.
        if let Some(diff) = self.scm.diff.as_mut() {
            diff.draft = None;
        }
    }

    // ---- keys for the diff -----------------------------------------------------------------

    /// Scroll and close keys while the diff or conflict view has focus and no text field does.
    /// `true` consumed.
    pub(crate) fn diff_key(&mut self, key: &KeyInput) -> bool {
        if !self.diff_has_focus() || self.scm_input_active() || self.focus() != FocusArea::Viewer {
            return false;
        }
        if self.scm.conflict.is_some() {
            let Some(view) = self.scm.conflict.as_mut() else {
                return false;
            };
            let page = (view.view_h.get() - LINE_H * 2.0).max(LINE_H * 4.0);
            match key {
                KeyInput::Up => view.scroll_by(-LINE_H * 3.0),
                KeyInput::Down => view.scroll_by(LINE_H * 3.0),
                KeyInput::PageUp => view.scroll_by(-page),
                KeyInput::PageDown => view.scroll_by(page),
                KeyInput::Home => view.scroll = 0.0,
                KeyInput::End => view.scroll = view.content_h(),
                KeyInput::Escape => {
                    self.close_conflict();
                    return true;
                }
                _ => return false,
            }
            view.scroll_by(0.0);
            return true;
        }
        let Some(diff) = self.scm.diff.as_mut() else {
            return false;
        };
        let page = (diff.view_h.get() - LINE_H * 2.0).max(LINE_H * 4.0);
        match key {
            KeyInput::Up => diff.scroll_by(-LINE_H * 3.0),
            KeyInput::Down => diff.scroll_by(LINE_H * 3.0),
            KeyInput::PageUp => diff.scroll_by(-page),
            KeyInput::PageDown => diff.scroll_by(page),
            KeyInput::Home => diff.scroll = 0.0,
            KeyInput::End => diff.scroll = diff.content_h(),
            KeyInput::Escape => {
                self.close_diff();
                return true;
            }
            _ => return false,
        }
        diff.scroll_by(0.0);
        true
    }
}
