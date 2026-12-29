//! Status-bar blame: who last changed the line the caret is on, read with `git blame -L` on a
//! worker once the caret rests.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use lumen_core::jobs::{Job, JobPoll};
use lumen_workspace::worktree_scan::{self, Blame};

use super::cleanup::age_label;
use crate::State;
use crate::status::StatusMessage;
use crate::types::{FocusArea, ViewerState};

/// How long the caret must rest on a line before git is asked.
const SETTLE: Duration = Duration::from_millis(250);

type Key = (PathBuf, usize);

#[derive(Debug, Default)]
pub(crate) struct BlameState {
    /// The file and line the caret is on now, with when it moved there.
    target: Option<(Key, Instant)>,
    running: Option<(Key, Job<Option<Blame>>)>,
    shown: Option<(Key, Option<Blame>)>,
    /// Cursor and text length last measured, so an idle tick does not recount lines.
    signature: Option<(usize, usize, usize)>,
}

/// 1-based line of byte offset `cursor` in `text`.
fn line_of(text: &str, cursor: usize) -> usize {
    let end = cursor.min(text.len());
    text.as_bytes()[..end]
        .iter()
        .filter(|byte| **byte == b'\n')
        .count()
        + 1
}

impl State {
    /// The file and 1-based line the editor (or the viewer's selected line) is on.
    fn blame_subject(&mut self) -> Option<Key> {
        if let Some(editor) = self.code.editor.as_ref() {
            let signature = (editor.cursor, editor.text.len(), editor.path.len());
            let path = self.ws.cwd.join(&editor.path);
            if self.ws.nav.blame.signature == Some(signature)
                && let Some(((known, line), _)) = &self.ws.nav.blame.target
                && *known == path
            {
                return Some((path, *line));
            }
            self.ws.nav.blame.signature = Some(signature);
            return Some((path, line_of(&editor.text, editor.cursor)));
        }
        self.ws.nav.blame.signature = None;
        let viewer = self.preview.viewer.as_ref()?;
        let line = viewer.selected_line?;
        (!viewer.is_binary).then(|| (self.ws.cwd.join(&viewer.path), line + 1))
    }

    pub(super) fn poll_blame(&mut self) -> bool {
        if !self.ws.nav.live {
            return false;
        }
        let mut changed = false;
        if let Some((key, job)) = self.ws.nav.blame.running.take() {
            match job.poll() {
                JobPoll::Pending => self.ws.nav.blame.running = Some((key, job)),
                JobPoll::Done(blame) => {
                    self.ws.nav.blame.shown = Some((key, blame));
                    changed = true;
                }
                JobPoll::Lost => {
                    self.ws.nav.blame.shown = Some((key, None));
                }
            }
        }
        let subject = self.blame_subject();
        let now = self.store.clock.now();
        match subject {
            None => {
                self.ws.nav.blame.target = None;
                if self.ws.nav.blame.shown.take().is_some() {
                    changed = true;
                }
            }
            Some(key) => {
                let moved = self
                    .ws
                    .nav
                    .blame
                    .target
                    .as_ref()
                    .is_none_or(|(known, _)| *known != key);
                if moved {
                    self.ws.nav.blame.target = Some((key.clone(), now));
                }
                let settled = self
                    .ws
                    .nav
                    .blame
                    .target
                    .as_ref()
                    .is_some_and(|(_, since)| self.store.clock.since(*since) >= SETTLE);
                let have = self
                    .ws
                    .nav
                    .blame
                    .shown
                    .as_ref()
                    .is_some_and(|(known, _)| *known == key)
                    || self
                        .ws
                        .nav
                        .blame
                        .running
                        .as_ref()
                        .is_some_and(|(known, _)| *known == key);
                if settled && !have && self.ws.nav.blame.running.is_none() {
                    let (file, line) = key.clone();
                    let root = file.parent().map(PathBuf::from).unwrap_or_default();
                    self.ws.nav.blame.running = Some((
                        key,
                        Job::spawn(crate::i18n::inherit(move || {
                            worktree_scan::blame_line(&root, &file, line)
                        })),
                    ));
                }
            }
        }
        changed
    }

    /// Scenes: show `blame` in the status bar without asking git.
    pub(super) fn seed_blame(&mut self, blame: Blame) {
        self.ws.nav.blame.shown = Some(((PathBuf::new(), 1), Some(blame)));
    }

    /// Scenes: the blame of `line` (1-based) of `path`, as if git had answered.
    pub(crate) fn seed_inline_blame(&mut self, path: &str, line: usize, blame: Blame) {
        self.ws.nav.blame.shown = Some(((self.ws.cwd.join(path), line), Some(blame)));
    }

    pub(super) fn blame_pending(&self) -> bool {
        self.ws.nav.blame.running.is_some()
            || self.ws.nav.blame.target.as_ref().is_some_and(|(key, _)| {
                self.ws
                    .nav
                    .blame
                    .shown
                    .as_ref()
                    .is_none_or(|(known, _)| known != key)
            })
    }

    /// Open the commit that last touched the caret line in the viewer with `git show`.
    /// Runs off the UI thread; an uncommitted line has no commit to open.
    pub fn open_blame_commit(&mut self) {
        let commit = self
            .ws
            .nav
            .blame
            .shown
            .as_ref()
            .and_then(|(_, blame)| blame.as_ref())
            .map(|blame| blame.commit.clone())
            .unwrap_or_default();
        if commit.is_empty() {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.uncommitted_line_no_commit_to_open",
            ));
            return;
        }
        let shown = commit.clone();
        self.git_task(
            &["--no-pager", "show", "--no-color", &commit],
            move |s, result| match result {
                Ok(text) if s.task_workspace_is_current() => s.show_commit_viewer(&shown, &text),
                Ok(_) => {
                    s.status = StatusMessage::info(crate::i18n::tr(
                        "state.msg.commit_view_finished_after_the_workspace_changed",
                    ));
                }
                Err(err) => {
                    s.status = StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.git_show_failed_err",
                        &[(
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        )],
                    ));
                }
            },
        );
    }

    /// Show `git show` output in the viewer under `git show <commit>`.
    pub(crate) fn show_commit_viewer(&mut self, commit: &str, output: &str) {
        if output.trim().is_empty() {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.commit_commit_is_empty",
                &[(
                    "commit",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&commit)),
                )],
            ));
            return;
        }
        let path = format!("git show {commit}");
        let all_lines: Vec<&str> = output.lines().collect();
        let truncated = all_lines.len() > 3000 || output.len() > 300_000;
        let lines: Vec<String> = all_lines
            .iter()
            .take(3000)
            .map(|line| (*line).to_owned())
            .collect();
        let size = output.len() as u64;
        self.drop_clean_editor();
        self.preview.viewer = Some(ViewerState {
            rev: 0,
            path: path.clone(),
            is_binary: false,
            size,
            lines: std::sync::Arc::new(lines),
            image_png: None,
            encoding: None,
            eol: None,
            truncated,
            search: String::new(),
            search_matches: Vec::new(),
            search_index: 0,
            selected_line: None,
        });
        self.reveal_inspector();
        self.preview.viewer_scroll = 0.0;
        self.set_focus(FocusArea::Viewer);
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.viewing_path",
            &[(
                "path",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
            )],
        ));
        self.save();
    }

    /// The blame annotation drawn after source line `line` (0-based) when inline blame is on and
    /// the answer for exactly that line has arrived.
    pub fn inline_blame(&self, line: usize) -> Option<String> {
        if !self.app.settings_ui.prefs.editor_inline_blame {
            return None;
        }
        let ((path, shown_line), _) = self.ws.nav.blame.shown.as_ref()?;
        let viewer_path = self
            .code
            .editor
            .as_ref()
            .map(|editor| editor.path.as_str())
            .or_else(|| {
                self.preview
                    .viewer
                    .as_ref()
                    .map(|viewer| viewer.path.as_str())
            })?;
        if *shown_line != line + 1 || *path != self.ws.cwd.join(viewer_path) {
            return None;
        }
        self.blame_chip()
    }

    /// `Ada Lovelace, 3d ago · Fix the thing` for the line under the caret; `None` when there is
    /// no editor, the file is not tracked or git has not answered yet.
    pub fn blame_chip(&self) -> Option<String> {
        let (_, blame) = self.ws.nav.blame.shown.as_ref()?;
        let blame = blame.as_ref()?;
        let when = if blame.time == 0 {
            String::new()
        } else {
            format!(", {}", age_label(self.display_now_secs(), blame.time))
        };
        Some(format!("{}{when} · {}", blame.author, blame.summary))
    }
}
