//! File-explorer visibility, git decorations, selection, drag-drop, inline inputs and filter.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use lumen_core::jobs::{Job, JobPoll};

use super::model::{
    FILE_DRAG_SLOP, FileDrag, FileFilter, FilePress, HISTORY_MAX, InlineEdit, drop_dir_from_key,
    inline_field, join_rel, new_field, parent_of,
};
use super::view::{FileInlineView, InlineMode, SelectMode};
use crate::State;
use crate::status::StatusMessage;
use crate::types::FocusArea;
use lumen_git::status::read_git_status;
use lumen_workspace::file_ops::FileOp;
use lumen_workspace::file_ops::{work_create, work_move};

/// A git status read rests this many times its own duration before an observed change reads
/// again.
const GIT_REST_FACTOR: u32 = 5;
/// The shortest rest, so a quick repository is not read for every batch of changes.
const GIT_REST_MIN: Duration = Duration::from_secs(1);
/// The longest rest, so a slow repository still shows changes within seconds.
const GIT_REST_MAX: Duration = Duration::from_secs(5);

impl State {
    // ---- visibility and decorations ---------------------------------------------------------

    pub fn file_show_dotfiles(&self) -> bool {
        self.files.tree.explorer.visible.dotfiles
    }

    pub fn file_show_ignored(&self) -> bool {
        self.files.tree.explorer.visible.ignored
    }

    /// Show or hide dotfiles.
    pub fn toggle_file_dotfiles(&mut self) {
        self.files.tree.explorer.visible.dotfiles = !self.files.tree.explorer.visible.dotfiles;
        self.bump_file_tree();
        self.file_rows_changed();
        let shown = self.files.tree.explorer.visible.dotfiles;
        self.status = StatusMessage::info(if shown {
            lumen_i18n::tr("state.msg.showing_dotfiles")
        } else {
            lumen_i18n::tr("state.msg.hiding_dotfiles")
        });
    }

    /// Show or hide git-ignored files.
    pub fn toggle_file_ignored(&mut self) {
        self.files.tree.explorer.visible.ignored = !self.files.tree.explorer.visible.ignored;
        self.bump_file_tree();
        self.file_rows_changed();
        let shown = self.files.tree.explorer.visible.ignored;
        self.status = StatusMessage::info(if shown {
            lumen_i18n::tr("state.msg.showing_git_ignored_files")
        } else {
            lumen_i18n::tr("state.msg.hiding_git_ignored_files")
        });
    }

    // ---- git status job ---------------------------------------------------------------------

    /// Read git status for the tree. One read at a time per folder: requests that arrive while
    /// it runs collapse into one follow-up, so a busy agent cannot pile up `git` processes.
    pub(crate) fn start_file_git_job(&mut self) {
        // A test binary starts in the folder of its crate: git is not asked about the checkout.
        if !lumen_common::host::allows(&self.ws.cwd) {
            return;
        }
        if let Some((cwd, _)) = self.files.tree.explorer.git_job.as_ref()
            && *cwd == self.ws.cwd
        {
            self.files.tree.explorer.git_dirty = true;
            return;
        }
        self.files.tree.explorer.git_dirty = false;
        self.files.tree.explorer.git_churn = false;
        self.files.tree.explorer.git_due = None;
        self.files.tree.explorer.git_started = Some(Instant::now());
        let cwd = self.ws.cwd.clone();
        let timeout = self.ws.shell_timeout;
        let dir = cwd.clone();
        self.files.tree.explorer.git_job =
            Some((cwd, Job::spawn(move || read_git_status(&dir, timeout))));
    }

    /// The file watcher saw a change. Unlike [`Self::start_file_git_job`], which answers a
    /// command at once, this waits until the last read has rested in proportion to how long it
    /// took, so a stream of edits does not keep `git` running back to back.
    pub(crate) fn file_git_changed(&mut self) {
        let explorer = &mut self.files.tree.explorer;
        if explorer
            .git_job
            .as_ref()
            .is_some_and(|(cwd, _)| *cwd == self.ws.cwd)
        {
            explorer.git_churn = true;
            return;
        }
        match &explorer.git_rest {
            Some((read, until)) if *read == self.ws.cwd && Instant::now() < *until => {
                explorer.git_due = Some(*until);
            }
            _ => self.start_file_git_job(),
        }
    }

    pub(crate) fn poll_file_git_status(&mut self) -> bool {
        let Some((cwd, job)) = self.files.tree.explorer.git_job.as_ref() else {
            if self
                .files
                .tree
                .explorer
                .git_due
                .is_some_and(|due| Instant::now() >= due)
            {
                self.start_file_git_job();
            }
            return false;
        };
        let current = *cwd == self.ws.cwd;
        let read = match job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(read) => Some(read),
            JobPoll::Lost => None,
        };
        if let Some((cwd, _)) = self.files.tree.explorer.git_job.take() {
            let took = self
                .files
                .tree
                .explorer
                .git_started
                .map_or(Duration::ZERO, |at| at.elapsed());
            let rest = took
                .saturating_mul(GIT_REST_FACTOR)
                .clamp(GIT_REST_MIN, GIT_REST_MAX);
            self.files.tree.explorer.git_rest = Some((cwd, Instant::now() + rest));
        }
        let changed = match read {
            Some(read) if current => {
                self.files.tree.explorer.git = read;
                self.bump_file_tree();
                self.file_rows_changed();
                true
            }
            _ => false,
        };
        if self.files.tree.explorer.git_dirty {
            self.start_file_git_job();
        } else if std::mem::take(&mut self.files.tree.explorer.git_churn) {
            self.file_git_changed();
        }
        changed
    }

    // ---- selection --------------------------------------------------------------------------

    /// Decode an explorer row element key (`file.<path>` / `dir.<path>`).
    pub(crate) fn file_key_target(&self, key: &str) -> Option<(String, bool)> {
        if let Some(path) = key.strip_prefix("file.") {
            return Some((path.to_owned(), false));
        }
        key.strip_prefix("dir.").map(|path| (path.to_owned(), true))
    }

    pub fn file_selected_paths(&self) -> &[String] {
        &self.files.tree.explorer.selected
    }

    pub fn file_is_selected(&self, path: &str) -> bool {
        self.files
            .tree
            .explorer
            .selected
            .iter()
            .any(|item| item == path)
    }

    pub fn file_cursor(&self) -> Option<&str> {
        self.files.tree.explorer.cursor.as_deref()
    }

    pub fn file_drag_target(&self) -> Option<&str> {
        self.files
            .tree
            .explorer
            .drag
            .as_ref()
            .and_then(|drag| drag.over.as_deref())
    }

    /// Selection targets for a context-menu action on `path`: the whole selection when the row is
    /// part of a multi-selection, otherwise just the row.
    pub fn file_menu_targets(&self, path: &str) -> Vec<String> {
        let selected = &self.files.tree.explorer.selected;
        if selected.len() > 1 && selected.iter().any(|item| item == path) {
            selected.clone()
        } else {
            vec![path.to_owned()]
        }
    }

    pub fn file_select(&mut self, path: &str, mode: SelectMode) {
        let path = path.trim_matches('/').to_owned();
        match mode {
            SelectMode::Single => {
                self.files.tree.explorer.selected = vec![path.clone()];
                self.files.tree.explorer.anchor = Some(path.clone());
                self.files.tree.explorer.cursor = Some(path);
            }
            SelectMode::Toggle => {
                if let Some(index) = self
                    .files
                    .tree
                    .explorer
                    .selected
                    .iter()
                    .position(|item| *item == path)
                {
                    self.files.tree.explorer.selected.remove(index);
                } else {
                    self.files.tree.explorer.selected.push(path.clone());
                }
                self.files.tree.explorer.anchor = Some(path.clone());
                self.files.tree.explorer.cursor = Some(path);
            }
            SelectMode::Range => {
                let rows = self.file_rows();
                let anchor = self
                    .files
                    .tree
                    .explorer
                    .anchor
                    .clone()
                    .or_else(|| self.files.tree.explorer.cursor.clone())
                    .unwrap_or_else(|| path.clone());
                let from = rows.iter().position(|row| row.path == anchor);
                let to = rows.iter().position(|row| row.path == path);
                if let (Some(from), Some(to)) = (from, to) {
                    let (lo, hi) = if from <= to { (from, to) } else { (to, from) };
                    self.files.tree.explorer.selected =
                        rows[lo..=hi].iter().map(|row| row.path.clone()).collect();
                } else {
                    self.files.tree.explorer.selected = vec![path.clone()];
                }
                self.files.tree.explorer.cursor = Some(path);
            }
        }
    }

    pub fn file_select_all(&mut self) {
        let paths: Vec<String> = self
            .file_rows()
            .iter()
            .map(|row| row.path.clone())
            .collect();
        if paths.is_empty() {
            return;
        }
        self.files.tree.explorer.cursor = paths.first().cloned();
        self.files.tree.explorer.anchor = paths.first().cloned();
        self.files.tree.explorer.selected = paths;
    }

    pub(super) fn clear_missing_selection(&mut self) {
        let rows = self.file_rows();
        let live: HashSet<&str> = rows.iter().map(|row| row.path.as_str()).collect();
        self.files
            .tree
            .explorer
            .selected
            .retain(|path| live.contains(path.as_str()));
        if self
            .files
            .tree
            .explorer
            .cursor
            .as_deref()
            .is_some_and(|cursor| !live.contains(cursor))
        {
            self.files.tree.explorer.cursor = self.files.tree.explorer.selected.last().cloned();
        }
        if self
            .files
            .tree
            .explorer
            .anchor
            .as_deref()
            .is_some_and(|anchor| !live.contains(anchor))
        {
            self.files.tree.explorer.anchor = None;
        }
    }

    // ---- pointer selection and drag-drop ----------------------------------------------------

    pub(crate) fn file_row_pointer_down(
        &mut self,
        path: &str,
        is_dir: bool,
        cmd: bool,
        shift: bool,
        pos: (f32, f32),
    ) {
        let _ = is_dir;
        self.set_focus(FocusArea::Files);
        self.set_focused_group(lumen_core::dock::PRIMARY_GROUP);
        self.files.tree.explorer.press = Some(FilePress {
            path: path.to_owned(),
            start: pos,
        });
        if cmd {
            self.file_select(path, SelectMode::Toggle);
            self.files.tree.explorer.suppress_activate = true;
        } else if shift {
            self.file_select(path, SelectMode::Range);
            self.files.tree.explorer.suppress_activate = true;
        } else {
            // Keep a multi-selection when pressing one of its rows: a drag carries all of
            // them; a plain click collapses to the row on release (see `file_row_pressed`).
            if !(self.files.tree.explorer.selected.len() > 1 && self.file_is_selected(path)) {
                self.file_select(path, SelectMode::Single);
            }
            self.files.tree.explorer.suppress_activate = false;
        }
    }

    /// A row's press handler (pointer click or keyboard activation).
    pub fn file_row_pressed(&mut self, path: &str, is_dir: bool) {
        let preview_click = std::mem::take(&mut self.files.tree.open_preview_click);
        if std::mem::take(&mut self.files.tree.explorer.suppress_activate) {
            return;
        }
        self.file_select(path, SelectMode::Single);
        if is_dir {
            self.toggle_dir(path);
        } else if preview_click {
            // Single click in the file tree reuses a preview tab until edited, pinned or moved.
            self.open_file_preview(path);
        } else {
            self.open_file(path);
        }
    }

    /// Pointer move while a row press may turn into a drag. True when the drag preview changed.
    pub(crate) fn file_pointer_move(&mut self, x: f32, y: f32) -> bool {
        if self.files.tree.explorer.drag.is_none()
            && let Some(press) = self.files.tree.explorer.press.clone()
            && (x - press.start.0).hypot(y - press.start.1) >= FILE_DRAG_SLOP
        {
            let paths = if self.file_is_selected(&press.path)
                && self.files.tree.explorer.selected.len() > 1
            {
                self.files.tree.explorer.selected.clone()
            } else {
                vec![press.path]
            };
            self.files.tree.explorer.drag = Some(FileDrag { paths, over: None });
            self.files.tree.explorer.suppress_activate = true;
            self.files.tree.explorer.press = None;
            self.files_update_drag_target();
            return true;
        }
        if self.files.tree.explorer.drag.is_some() {
            return self.files_update_drag_target();
        }
        false
    }

    /// Recompute the drop folder from the hovered row key.
    pub(crate) fn files_update_drag_target(&mut self) -> bool {
        let target = self.frame.hovered.as_deref().and_then(drop_dir_from_key);
        let target = target.filter(|dir| {
            self.files.tree.explorer.drag.as_ref().is_some_and(|drag| {
                !drag.paths.iter().any(|path| {
                    path == dir || dir.starts_with(&format!("{path}/")) || parent_of(path) == *dir
                })
            })
        });
        let Some(drag) = self.files.tree.explorer.drag.as_mut() else {
            return false;
        };
        if drag.over == target {
            return false;
        }
        drag.over = target;
        true
    }

    /// Pointer up: drop a dragged selection on the folder under the pointer.
    pub(crate) fn file_pointer_up(&mut self, key: Option<&str>) {
        self.files.tree.explorer.press = None;
        let Some(mut drag) = self.files.tree.explorer.drag.take() else {
            return;
        };
        if let Some(dir) = key.and_then(drop_dir_from_key) {
            drag.over = Some(dir);
        }
        if let Some(dir) = drag.over {
            self.move_file_paths(&drag.paths, &dir);
        }
    }

    // ---- inline rename and create -----------------------------------------------------------

    pub fn file_inline(&self) -> Option<FileInlineView> {
        self.files
            .tree
            .explorer
            .inline
            .as_ref()
            .map(|inline| FileInlineView {
                mode: inline.mode,
                target: inline.target.clone(),
                text: inline.field.text().to_owned(),
            })
    }

    pub fn start_inline_rename(&mut self, path: &str) {
        let path = path.trim_matches('/');
        if path.is_empty() {
            return;
        }
        let name = path.rsplit_once('/').map_or(path, |(_, name)| name);
        self.files.tree.explorer.inline = Some(InlineEdit {
            mode: InlineMode::Rename,
            target: path.to_owned(),
            field: inline_field(name),
        });
        self.files.tree.explorer.cursor = Some(path.to_owned());
        self.files.tree.explorer.selected = vec![path.to_owned()];
        self.focus_files_pane();
        self.status = StatusMessage::info(lumen_i18n::tr(
            "state.msg.rename_enter_to_confirm_esc_to_cancel",
        ));
    }

    pub fn start_inline_new(&mut self, dir: &str, is_dir: bool) {
        let dir = dir.trim_matches('/').to_owned();
        self.files.tree.explorer.inline = Some(InlineEdit {
            mode: if is_dir {
                InlineMode::NewFolder
            } else {
                InlineMode::NewFile
            },
            target: dir,
            field: inline_field(""),
        });
        self.focus_files_pane();
        self.status = StatusMessage::info(if is_dir {
            lumen_i18n::tr("state.msg.new_folder_enter_to_create_esc_to_cancel")
        } else {
            lumen_i18n::tr("state.msg.new_file_enter_to_create_esc_to_cancel")
        });
    }

    pub fn cancel_inline(&mut self) {
        if self.files.tree.explorer.inline.take().is_some() {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.cancelled"));
        }
    }

    pub(super) fn inline_commit_error(&mut self, message: String, inline: InlineEdit) {
        self.status = StatusMessage::error(message);
        if self.files.tree.explorer.inline.is_none() {
            self.files.tree.explorer.inline = Some(inline);
        }
    }

    pub fn commit_inline(&mut self) {
        let Some(inline) = self.files.tree.explorer.inline.take() else {
            return;
        };
        let name = inline.field.text().trim().to_owned();
        if name.is_empty()
            || name == "."
            || name == ".."
            || name.contains('/')
            || name.contains('\\')
        {
            self.inline_commit_error(
                lumen_i18n::tr_args(
                    "state.msg.invalid_name_name",
                    &[(
                        "name",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                    )],
                ),
                inline,
            );
            return;
        }
        match inline.mode {
            InlineMode::Rename => self.commit_inline_rename(inline, &name),
            InlineMode::NewFile | InlineMode::NewFolder => self.commit_inline_new(inline, &name),
        }
    }

    pub(super) fn commit_inline_rename(&mut self, inline: InlineEdit, name: &str) {
        let parent = parent_of(&inline.target);
        let to = join_rel(&parent, name);
        if to == inline.target {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.unchanged"));
            return;
        }
        let cwd = self.ws.cwd.clone();
        let from = inline.target;
        let (work_from, work_to) = (from.clone(), to.clone());
        self.spawn_task(
            lumen_i18n::tr_with("korean.msg.renaming_to", &[("from", &from), ("to", &to)]),
            move || work_move(&cwd, &work_from, &work_to),
            move |s, result| match result {
                Ok(()) => {
                    s.push_file_op(FileOp::Renamed {
                        pairs: vec![(from.clone(), to.clone())],
                    });
                    if s.preview
                        .viewer
                        .as_ref()
                        .is_some_and(|viewer| viewer.path == from)
                    {
                        s.close_viewer();
                    }
                    s.finish_tree_op(
                        lumen_i18n::tr_args(
                            "state.msg.renamed_from_to_to",
                            &[
                                (
                                    "from",
                                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&from)),
                                ),
                                ("to", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&to))),
                            ],
                        ),
                        Some(&to),
                    );
                }
                Err(err) => s.status = StatusMessage::error(err.to_string()),
            },
        );
    }

    pub(super) fn commit_inline_new(&mut self, inline: InlineEdit, name: &str) {
        let is_dir = inline.mode == InlineMode::NewFolder;
        let rel = join_rel(&inline.target, name);
        let cwd = self.ws.cwd.clone();
        let work_rel = rel.clone();
        let typed = name.to_owned();
        self.spawn_task(
            format!("Creating {rel}"),
            move || work_create(&cwd, &work_rel, is_dir),
            move |s, result| match result {
                Ok(()) => {
                    s.push_file_op(FileOp::Created {
                        paths: vec![rel.clone()],
                        is_dir,
                    });
                    s.finish_tree_op(
                        lumen_i18n::tr_args(
                            "state.msg.created_rel",
                            &[("rel", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&rel)))],
                        ),
                        Some(&rel),
                    );
                }
                Err(err) => {
                    let inline = InlineEdit {
                        mode: inline.mode,
                        target: inline.target.clone(),
                        field: inline_field(&typed),
                    };
                    s.inline_commit_error(err.to_string(), inline);
                }
            },
        );
    }

    pub(super) fn push_file_op(&mut self, op: FileOp) {
        self.files.tree.explorer.history.push(op);
        if self.files.tree.explorer.history.len() > HISTORY_MAX {
            self.files.tree.explorer.history.remove(0);
        }
        self.files.tree.explorer.future.clear();
    }

    pub(super) fn finish_tree_op(&mut self, done: String, select: Option<&str>) {
        if !self.task_workspace_is_current() {
            self.status = StatusMessage::from(lumen_i18n::tr_args(
                "state.msg.done_in_the_previous_workspace",
                &[(
                    "done",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&done)),
                )],
            ));
            return;
        }
        self.status = StatusMessage::success(done);
        self.refresh_files();
        if let Some(path) = select {
            self.files.tree.explorer.cursor = Some(path.to_owned());
            self.files.tree.explorer.selected = vec![path.to_owned()];
        }
    }

    // ---- filter box -------------------------------------------------------------------------

    pub fn file_filter_open(&self) -> bool {
        self.files.tree.explorer.filter.is_some()
    }

    /// The filter text and whether the box has keyboard focus.
    pub fn file_filter(&self) -> Option<(String, bool)> {
        self.files
            .tree
            .explorer
            .filter
            .as_ref()
            .map(|filter| (filter.field.text().to_owned(), filter.focused))
    }

    pub fn toggle_file_filter(&mut self) {
        if self.files.tree.explorer.filter.is_some() {
            self.clear_file_filter();
        } else {
            self.open_file_filter();
        }
    }

    pub fn open_file_filter(&mut self) {
        self.files.tree.explorer.filter = Some(FileFilter {
            field: new_field(""),
            focused: true,
        });
        self.focus_files_pane();
        self.bump_file_tree();
        self.file_rows_changed();
        self.status = StatusMessage::info(lumen_i18n::tr(
            "state.msg.filter_files_enter_to_apply_esc_to_clear",
        ));
    }

    pub fn focus_file_filter(&mut self) {
        if let Some(filter) = self.files.tree.explorer.filter.as_mut() {
            filter.focused = true;
        }
    }

    pub fn clear_file_filter(&mut self) {
        self.files.tree.explorer.filter = None;
        self.bump_file_tree();
        self.file_rows_changed();
    }

    /// Filter text the tree flattens with (empty when the box is closed).
    pub(crate) fn file_filter_query(&self) -> String {
        self.files
            .tree
            .explorer
            .filter
            .as_ref()
            .map(|filter| filter.field.text().trim().to_lowercase())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod git_job_tests {
    use crate::State;

    /// A state in a folder of the test's own: git is not asked about the checkout in which the
    /// test binary starts.
    fn state_in(dir: &lumen_common::testutil::TestDir) -> State {
        let mut state = State::new_with_data_dir(dir.join("data"));
        let folder = lumen_common::paths::canonicalize(dir).expect("the folder of the test");
        state.set_workspace(&folder);
        assert_eq!(state.ws.cwd, folder);
        state
    }

    #[test]
    fn git_status_reads_do_not_overlap_and_a_late_request_gets_one_follow_up() {
        let dir = lumen_common::testutil::TestDir::new("git-single-flight");
        let mut state = state_in(&dir);
        // Opening the folder may have started a read already.
        state.files.tree.explorer.git_job = None;
        state.start_file_git_job();
        assert!(!state.files.tree.explorer.git_dirty);
        state.start_file_git_job();
        state.start_file_git_job();
        assert!(state.files.tree.explorer.git_dirty);
        lumen_common::testutil::wait_for("both reads", || {
            state.poll_file_git_status();
            state.files.tree.explorer.git_job.is_none()
        });
        assert!(!state.files.tree.explorer.git_dirty);
    }

    #[test]
    fn an_observed_change_waits_out_the_rest_and_a_command_does_not() {
        let dir = lumen_common::testutil::TestDir::new("git-rest");
        let mut state = state_in(&dir);
        state.files.tree.explorer.git_job = None;
        state.start_file_git_job();
        lumen_common::testutil::wait_for("the first read", || {
            state.poll_file_git_status();
            state.files.tree.explorer.git_job.is_none()
        });
        let until = std::time::Instant::now() + std::time::Duration::from_secs(3600);
        state.files.tree.explorer.git_rest = Some((state.ws.cwd.clone(), until));
        state.file_git_changed();
        assert!(state.files.tree.explorer.git_job.is_none(), "resting");
        assert_eq!(state.files.tree.explorer.git_due, Some(until));
        assert!(!state.has_pending_io() || state.files.tree.explorer.git_job.is_none());
        state.start_file_git_job();
        assert!(
            state.files.tree.explorer.git_job.is_some(),
            "a command reads at once"
        );
        assert!(state.files.tree.explorer.git_due.is_none());
        // A change during the read asks for one more once it has rested.
        state.file_git_changed();
        assert!(state.files.tree.explorer.git_churn);
        lumen_common::testutil::wait_for("that read", || {
            state.poll_file_git_status();
            state.files.tree.explorer.git_job.is_none()
                || state.files.tree.explorer.git_due.is_some()
        });
        state.files.tree.explorer.git_due = Some(std::time::Instant::now());
        state.poll_file_git_status();
        assert!(state.files.tree.explorer.git_due.is_none());
    }
}
