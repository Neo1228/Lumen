use super::*;

impl State {
    /// The diff open in the Source Control tab.
    pub fn diff(&self) -> Option<&DiffView> {
        self.scm.diff.as_ref()
    }

    /// Lay the open diff's rows out again (layout, notes or draft changed).
    /// The code row height `diff` needs where it is shown now.
    pub(super) fn diff_line_h(&self, diff: &DiffView) -> f32 {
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
    pub fn diff_notes(&self) -> Vec<&lumen_git::notes::ReviewNote> {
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
        let Some(row) = diff
            .rows
            .iter()
            .position(|r| *r == lumen_git::diff::DiffRow::Draft)
        else {
            return;
        };
        let top = diff.row_top(row);
        let bottom = top + lumen_git::diff::DRAFT_H;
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

    pub(super) fn poll_diff_wrap(&mut self) -> bool {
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

    pub(super) fn diff_restore_place(&mut self, anchor: Option<lumen_git::diff::DiffRow>) {
        let Some(diff) = self.scm.diff.as_mut() else {
            return;
        };
        let line = match anchor {
            Some(lumen_git::diff::DiffRow::Line(i)) => Some(i),
            Some(lumen_git::diff::DiffRow::Pair(a, b)) => a.or(b),
            _ => None,
        };
        let row = line.and_then(|line| {
            diff.rows.iter().position(|r| match r {
                lumen_git::diff::DiffRow::Line(i) => *i == line,
                lumen_git::diff::DiffRow::Pair(a, b) => *a == Some(line) || *b == Some(line),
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
}
