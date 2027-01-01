use super::*;

impl State {
    pub(super) fn hunk_patch(&self, hunk: usize) -> Option<String> {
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
    pub(super) fn hunk_lines(&self, hunk: usize) -> Option<String> {
        let patch = self.hunk_patch(hunk)?;
        let body = &patch[patch.find("\n@@ ")? + 1..];
        Some(body.split_once('\n')?.1.to_owned())
    }

    /// Where the hunk a confirmation was asked about sits now; `None` when it is gone, changed
    /// or cannot be told from another.
    pub(super) fn find_asked_hunk(&self, asked: usize) -> Option<usize> {
        let seen = self.scm.confirm_seen.hunk.as_ref()?;
        if self.hunk_lines(asked).as_ref() == Some(seen) {
            return Some(asked);
        }
        let count = self.scm.diff.as_ref()?.hunks.len();
        let mut same = (0..count).filter(|i| self.hunk_lines(*i).as_ref() == Some(seen));
        let found = same.next()?;
        same.next().is_none().then_some(found)
    }

    pub(super) fn apply_hunk(&mut self, hunk: usize, args: &[&str], busy_label: &str, done: &str) {
        let unfiltered = self.scm.diff.as_ref().is_some_and(|diff| diff.unfiltered);
        let Some(patch) = self.hunk_patch(hunk) else {
            self.status = StatusMessage::error(lumen_i18n::tr(if unfiltered {
                "git.filter.whole_file"
            } else {
                "state.msg.this_diff_cannot_be_applied_hunk_by_hunk"
            }));
            return;
        };
        // The index against the last commit: both sides went through the filter.
        let of_index = |diff: &&DiffView| diff.source == DiffSource::Staged;
        let diff = self.scm.diff.as_ref().filter(|diff| !of_index(diff));
        let on_disk = diff.map(|diff| diff.path.clone());
        let step = Step {
            label: "Apply hunk",
            kind: StepKind::Apply {
                args: args.iter().map(|a| (*a).to_owned()).collect(),
                patch,
                on_disk,
            },
        };
        let op = ScmOp {
            busy: ScmBusy::Stage,
            label: busy_label.to_owned(),
            steps: vec![step],
            timeout: self.ws.shell_timeout,
            done: done.to_owned(),
            effect: Effect::ReloadDiff,
            accepted: crate::git::secrets::Accepted::default(),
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
            &lumen_i18n::tr("korean.msg.unstaged_the_hunk"),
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
            self.status = StatusMessage::error(lumen_i18n::tr("git.depth.changed_since_confirm"));
            return;
        };
        self.apply_hunk(
            hunk,
            &["-R", "--recount", "--whitespace=nowarn"],
            "git apply -R",
            &lumen_i18n::tr("korean.msg.discarded_the_hunk"),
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

    pub(super) fn scm_after_file_op(&mut self) {
        // The file moved to another area: the diff of the old area is gone with the next read.
        if let Some(diff) = self.scm.diff.as_mut() {
            diff.draft = None;
        }
    }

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
