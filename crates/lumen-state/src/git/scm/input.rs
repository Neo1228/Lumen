//! Typing into the panel's text fields: the commit message, the review-note draft and the base
//! picker's filter. The field that takes keys is the one whose element holds keyboard focus
//! (`ScmField::KEYS`), so moving focus anywhere else ends the editing without any state to undo.

use lumen_core::textfield::TextField;
use lumen_input::{Chord, ChordKey, KeyInput};

use crate::composer_field::field::edit_field_key;

use super::{InspectorTab, ScmField, ScmMenu};
use crate::State;
use crate::status::StatusMessage;

impl State {
    /// The text field that has keyboard focus, when the panel shows it.
    pub(crate) fn scm_field_focused(&self) -> Option<ScmField> {
        if !self.layout.inspector_open || self.inspector_tab() != InspectorTab::SourceControl {
            return None;
        }
        let key = self.composer.fields.kb_focus.as_deref()?;
        ScmField::KEYS
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, field)| *field)
    }

    /// True while a panel text field takes typed text (the host then routes Space and Enter to
    /// `on_key` instead of pressing a focused button).
    pub fn scm_input_active(&self) -> bool {
        self.scm_field_focused().is_some()
    }

    /// The field the view paints with a caret, when it has focus.
    pub fn scm_focused_field(&self) -> Option<ScmField> {
        self.scm_field_focused()
    }

    /// The text field of `field`.
    pub fn scm_field(&self, field: ScmField) -> &TextField {
        match field {
            ScmField::Message => &self.scm.message,
            ScmField::Note => &self.scm.note,
            ScmField::Filter => &self.scm.filter,
        }
    }

    fn scm_field_mut(&mut self, field: ScmField) -> &mut TextField {
        match field {
            ScmField::Message => &mut self.scm.message,
            ScmField::Note => &mut self.scm.note,
            ScmField::Filter => &mut self.scm.filter,
        }
    }

    /// Focus a field (a press on it). The host moves keyboard focus to the pressed element; this
    /// keeps the state in step when a press arrives without it (headless runs, tests). When the
    /// pointer is inside the field's last painted rectangle, the caret moves to the clicked spot.
    pub fn scm_focus_field(&mut self, field: ScmField) {
        for other in [ScmField::Message, ScmField::Note, ScmField::Filter] {
            self.scm_field_mut(other).set_preedit("");
        }
        self.composer.fields.kb_focus = Some(field.key().to_owned());
        self.scm.menu = self.scm.menu.filter(|menu| {
            // Typing into the filter keeps its picker open; focusing the message closes it.
            field == ScmField::Filter && *menu == ScmMenu::BaseRef
        });
        if self.scm_pointer_in_field(field).is_some() {
            let (x, y) = self.frame.pointer;
            self.scm_place_caret(field, x, y);
        }
    }

    /// Pointer position inside the field's last painted rectangle, relative to the field.
    fn scm_pointer_in_field(&self, field: ScmField) -> Option<(f32, f32)> {
        let (rx, ry, rw, rh) = self.scm_field_rect(field);
        if rw <= 0.0 || rh <= 0.0 {
            return None;
        }
        let widths = self.layout_widths();
        if widths.inspector <= 0.0 {
            return None;
        }
        // The Source Control body starts under the 35px tab strip and its 1px divider.
        let origin_x = self.layout.viewport.0.max(900.0) - widths.inspector;
        let lx = self.frame.pointer.0 - origin_x - rx;
        let ly = self.frame.pointer.1 - 36.0 - ry;
        (lx >= 0.0 && lx <= rw && ly >= 0.0 && ly <= rh).then_some((lx, ly))
    }

    /// Byte index of the point `(px, py)` inside `field`'s last painted rectangle.
    fn scm_index_at(&self, field: ScmField, px: f32, py: f32) -> Option<usize> {
        let (rx, ry, rw, rh) = self.scm_field_rect(field);
        if rw <= 0.0 || rh <= 0.0 {
            return None;
        }
        let widths = self.layout_widths();
        if widths.inspector <= 0.0 {
            return None;
        }
        let origin_x = self.layout.viewport.0.max(900.0) - widths.inspector;
        let x = px - origin_x - rx;
        let y = py - 36.0 - ry;
        if x < 0.0 || x > rw || y < 0.0 || y > rh {
            return None;
        }
        let (pad_x, pad_y, max_rows) = match field {
            ScmField::Message => (8.0, 6.0, 8),
            ScmField::Note => (8.0, 6.0, if self.scm.depth.pr.is_some() { 7 } else { 2 }),
            ScmField::Filter => (8.0, 5.0, 1),
        };
        const LINE_H: f32 = 16.0;
        const FS_SMALL: f32 = 12.0;
        let text = self.scm_field(field).text().to_owned();
        let text_w = (rw - 18.0).max(40.0);
        let measure = |s: &str| lumen_input::measure_text(s, FS_SMALL, false, false);
        let laid = lumen_core::textfield::wrap::layout(&text, text_w, &measure);
        let rows = laid.lines.len().clamp(1, max_rows);
        let caret = self.scm_field(field).caret().min(text.len());
        let caret_line = laid.line_of(caret);
        let first = if caret_line >= rows {
            caret_line + 1 - rows
        } else {
            0
        }
        .min(laid.lines.len().saturating_sub(rows));
        let rel_x = (x - pad_x).max(0.0);
        let rel_y = (y - pad_y).max(0.0);
        let offset = ((rel_y / LINE_H).floor() as usize).min(rows - 1);
        let line = (first + offset).min(laid.lines.len().saturating_sub(1));
        Some(laid.index_at(&text, line, rel_x, &measure))
    }

    /// Place the caret of `field` at the clicked point `(x, y)` inside the field.
    fn scm_place_caret(&mut self, field: ScmField, x: f32, y: f32) {
        let Some(index) = self.scm_index_at(field, x, y) else {
            return;
        };
        self.scm_edit(field, |f| {
            f.set_preedit("");
            f.move_to(index, false);
        });
        if field == ScmField::Filter {
            self.scm.scroll = 0.0;
        }
    }

    /// A press on a panel field: focus, move the caret, double-click a word, triple-click a line,
    /// and start a drag selection.
    pub(crate) fn scm_pointer_down(&mut self, field: ScmField, shift: bool, clicks: u8) {
        self.composer.fields.drag_scm = None;
        self.scm_focus_field(field);
        let Some(index) = self.scm_index_at(field, self.frame.pointer.0, self.frame.pointer.1)
        else {
            return;
        };
        match clicks {
            2 => {
                let text = self.scm_field(field).text().to_owned();
                let start = lumen_core::textfield::boundary::word_left(
                    &text,
                    lumen_core::textfield::boundary::next(&text, index),
                );
                let end = lumen_core::textfield::boundary::word_right(&text, start);
                self.scm_edit(field, |f| f.select(start.min(index)..end.max(index)));
            }
            3 => {
                let text = self.scm_field(field).text().to_owned();
                let start = lumen_core::textfield::boundary::line_start(&text, index);
                let end = lumen_core::textfield::boundary::line_end(&text, index);
                self.scm_edit(field, |f| f.select(start..end));
            }
            _ => {
                self.scm_edit(field, |f| {
                    f.set_preedit("");
                    f.move_to(index, shift);
                });
                self.composer.fields.drag_scm = Some(field);
            }
        }
        if field == ScmField::Filter {
            self.scm.scroll = 0.0;
        }
    }

    /// Drag-extend the selection of the panel field being dragged.
    pub(crate) fn scm_pointer_drag(&mut self, field: ScmField, x: f32, y: f32) -> bool {
        let Some(index) = self.scm_index_at(field, x, y) else {
            return false;
        };
        let before = self
            .scm_field(field)
            .selection()
            .zip(Some(self.scm_field(field).caret()));
        self.scm_edit(field, |f| f.move_to(index, true));
        let after = self
            .scm_field(field)
            .selection()
            .zip(Some(self.scm_field(field).caret()));
        before != after
    }

    /// Caret rectangle of the focused panel field, for the IME candidate window.
    pub fn scm_caret_rect(&self) -> Option<(f32, f32, f32, f32)> {
        let field = self.scm_field_focused()?;
        let (rx, ry, width, _) = self.scm_field_rect(field);
        if width <= 0.0 {
            return None;
        }
        let widths = self.layout_widths();
        if widths.inspector <= 0.0 {
            return None;
        }
        let origin_x = self.layout.viewport.0.max(900.0) - widths.inspector;
        let (pad_x, pad_y, max_rows) = match field {
            ScmField::Message => (8.0, 6.0, 8),
            ScmField::Note => (8.0, 6.0, 2),
            ScmField::Filter => (8.0, 5.0, 1),
        };
        const LINE_H: f32 = 16.0;
        const FS_SMALL: f32 = 12.0;
        let display = crate::composer_field::field::field_display(self.scm_field(field), false);
        let text = display.text;
        let text_w = (width - 18.0).max(40.0);
        let measure = |s: &str| lumen_input::measure_text(s, FS_SMALL, false, false);
        let laid = lumen_core::textfield::wrap::layout(&text, text_w, &measure);
        let rows = laid.lines.len().clamp(1, max_rows);
        let caret = display.caret.min(text.len());
        let caret_line = laid.line_of(caret);
        let first = if caret_line >= rows {
            caret_line + 1 - rows
        } else {
            0
        }
        .min(laid.lines.len().saturating_sub(rows));
        let line = *laid.lines.get(caret_line)?;
        let prefix = text
            .get(line.start..caret.clamp(line.start, line.end))
            .unwrap_or("");
        let x = origin_x + rx + pad_x + measure(prefix);
        let y = 36.0 + ry + pad_y + (caret_line - first) as f32 * LINE_H + 1.0;
        Some((x, y, 1.5, LINE_H))
    }

    /// Edit `field`, dropping the IME preedit first (a committed edit replaces it).
    fn scm_edit<R>(&mut self, field: ScmField, edit: impl FnOnce(&mut TextField) -> R) -> R {
        let out = edit(self.scm_field_mut(field));
        self.scm_after_edit(field);
        out
    }

    fn scm_after_edit(&mut self, field: ScmField) {
        if field == ScmField::Message && self.scm.amending && self.scm.message.is_empty() {
            // Emptying the box of an amend leaves it a plain commit box.
            self.scm.amending = false;
        }
    }

    /// A plain key for the focused panel field. `true` when consumed.
    pub(crate) fn scm_key(&mut self, key: &KeyInput) -> bool {
        if matches!(key, KeyInput::Escape) {
            if self.scm.stop.is_some() {
                self.scm.stop = None;
                return true;
            }
            if self.scm.confirm.is_some() {
                self.scm.confirm = None;
                return true;
            }
            if self.scm.depth.confirm.is_some() {
                self.scm.depth.confirm = None;
                return true;
            }
            if self.scm.depth.pr.is_some() && !self.scm.depth.pr.as_ref().is_some_and(|d| d.busy) {
                self.scm_pr_cancel();
                return true;
            }
            if self.scm.depth.branch_edit.is_some() {
                self.scm_branch_cancel_edit();
                self.composer.fields.kb_focus = None;
                return true;
            }
            if self.scm.menu.is_some() && self.scm_field_focused().is_none() {
                self.scm.menu = None;
                return true;
            }
        }
        let Some(field) = self.scm_field_focused() else {
            return false;
        };
        let single = field == ScmField::Filter;
        match key {
            KeyInput::Text(_)
            | KeyInput::Preedit(_)
            | KeyInput::Backspace
            | KeyInput::Delete
            | KeyInput::Left
            | KeyInput::Right
            | KeyInput::Home
            | KeyInput::End => {
                self.scm_edit(field, |f| {
                    edit_field_key(f, key);
                });
                if single {
                    self.scm.scroll = 0.0;
                }
            }
            KeyInput::Newline => {
                if !single {
                    self.scm_edit(field, |f| f.insert_newline());
                }
            }
            KeyInput::Enter => self.scm_enter(field),
            KeyInput::Up => {
                if !single {
                    self.scm_edit(field, |f| {
                        if !f.move_up(false) {
                            f.move_doc_start(false);
                        }
                    });
                }
            }
            KeyInput::Down => {
                if !single {
                    self.scm_edit(field, |f| {
                        if !f.move_down(false) {
                            f.move_doc_end(false);
                        }
                    });
                }
            }
            KeyInput::SelectAll => self.scm_edit(field, TextField::select_all),
            KeyInput::Undo => {
                self.scm_edit(field, |f| {
                    f.undo();
                });
            }
            KeyInput::Redo => {
                self.scm_edit(field, |f| {
                    f.redo();
                });
            }
            KeyInput::Cut => self.scm_cut(field),
            KeyInput::Copy => {
                if !self.scm_copy(field) {
                    self.status =
                        StatusMessage::info(lumen_i18n::tr("state.msg.select_text_to_copy"));
                }
            }
            KeyInput::Escape => self.scm_escape(field),
            KeyInput::Paste => {}
            _ => return false,
        }
        true
    }

    fn scm_copy(&mut self, field: ScmField) -> bool {
        let Some(text) = self.scm_field(field).copy().map(str::to_owned) else {
            return false;
        };
        self.status = StatusMessage::from(if self.clipboard_set(&text) {
            crate::status::copied_selection()
        } else {
            crate::status::copy_failed()
        });
        true
    }

    fn scm_cut(&mut self, field: ScmField) {
        if self.scm_copy(field) {
            self.scm_edit(field, |f| f.cut());
        }
    }

    fn scm_enter(&mut self, field: ScmField) {
        match field {
            ScmField::Message => {
                self.scm_edit(field, |f| f.insert_newline());
            }
            ScmField::Note if self.scm.depth.pr.is_some() => {
                self.scm_edit(field, |f| f.insert_newline());
            }
            ScmField::Note => self.note_submit(),
            ScmField::Filter => {
                if self.scm.depth.pr.is_some() {
                    let next = match self.scm.depth.pr.as_ref().map(|d| d.active) {
                        Some(lumen_git::scm::history::PrField::Title) => {
                            lumen_git::scm::history::PrField::Body
                        }
                        _ => lumen_git::scm::history::PrField::Title,
                    };
                    self.scm_pr_focus(next);
                } else if self.scm.depth.branch_edit.is_some() {
                    self.scm_branch_commit_edit();
                } else if self.scm.depth.view == super::ScmView::Stashes {
                    self.scm_stash_push();
                } else if self.scm.menu == Some(ScmMenu::BaseRef) {
                    let first = self.scm_refs().first().map(|name| (*name).to_owned());
                    if let Some(name) = first {
                        self.scm_pick_base(Some(name));
                    }
                }
            }
        }
    }

    fn scm_escape(&mut self, field: ScmField) {
        match field {
            ScmField::Message => self.composer.fields.kb_focus = None,
            ScmField::Note => self.note_cancel(),
            ScmField::Filter if self.scm.depth.pr.is_some() => self.scm_pr_cancel(),
            ScmField::Filter => {
                if self.scm.filter.is_empty() {
                    self.scm.menu = None;
                    self.scm.filter_open = false;
                    self.composer.fields.kb_focus = None;
                } else {
                    self.scm.filter.set_text("");
                    self.scm.scroll = 0.0;
                }
            }
        }
    }

    /// A chord (a key with Shift, Alt or Cmd) for the focused panel field. `true` when consumed.
    pub(crate) fn scm_chord(&mut self, chord: Chord) -> bool {
        let Some(field) = self.scm_field_focused() else {
            return false;
        };
        let single = field == ScmField::Filter;
        let (shift, alt, cmd) = (chord.mods.shift, chord.mods.alt, chord.mods.cmd);
        match chord.key {
            ChordKey::Enter if cmd && !shift => match field {
                ScmField::Message => self.scm_commit_shortcut(),
                ScmField::Note if self.scm.depth.pr.is_some() => self.scm_pr_submit(),
                ScmField::Note => self.note_submit(),
                ScmField::Filter if self.scm.depth.pr.is_some() => self.scm_pr_submit(),
                ScmField::Filter => {}
            },
            ChordKey::Left | ChordKey::Right => {
                let right = chord.key == ChordKey::Right;
                self.scm_edit(field, |f| match (cmd, alt, right) {
                    (true, _, true) => f.move_line_end(shift),
                    (true, _, false) => f.move_line_start(shift),
                    (false, true, true) => f.move_word_right(shift),
                    (false, true, false) => f.move_word_left(shift),
                    (false, false, true) => f.move_right(shift),
                    (false, false, false) => f.move_left(shift),
                });
            }
            ChordKey::Up | ChordKey::Down if !single && !alt => {
                let down = chord.key == ChordKey::Down;
                self.scm_edit(field, |f| match (cmd, down) {
                    (true, true) => f.move_doc_end(shift),
                    (true, false) => f.move_doc_start(shift),
                    (false, true) => {
                        if !f.move_down(shift) {
                            f.move_doc_end(shift);
                        }
                    }
                    (false, false) => {
                        if !f.move_up(shift) {
                            f.move_doc_start(shift);
                        }
                    }
                });
            }
            ChordKey::Home | ChordKey::End => {
                let end = chord.key == ChordKey::End;
                self.scm_edit(field, |f| match (cmd, end) {
                    (true, true) => f.move_doc_end(shift),
                    (true, false) => f.move_doc_start(shift),
                    (false, true) => f.move_line_end(shift),
                    (false, false) => f.move_line_start(shift),
                });
            }
            ChordKey::Backspace if cmd => {
                self.scm_edit(field, |f| f.delete_to_line_start());
            }
            ChordKey::Backspace if alt => {
                self.scm_edit(field, |f| f.delete_word_back());
            }
            ChordKey::Delete if alt => {
                self.scm_edit(field, |f| f.delete_word_forward());
            }
            _ => return false,
        }
        true
    }
}
