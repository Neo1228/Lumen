//! The one pure text-field model behind Lumen's composer, file editor and picker queries.
//!
//! A [`TextField`] owns a string, a caret, an optional selection anchor, an IME preedit slot, a
//! sticky column for vertical moves and an undo stack. Offsets are byte offsets that always rest
//! on grapheme-cluster boundaries (ZWJ emoji, Hangul jamo, combining marks and CRLF are one step);
//! `caret_index`/`set_caret_index` speak grapheme indices. Nothing here touches the clipboard,
//! the clock or a font: `cut`/`copy` return the text, `insert` takes pasted text, and visual
//! (wrapped) geometry lives in [`wrap`], which takes a measure closure.
//!
//! Hosts that keep their text elsewhere (`State::draft`, an editor buffer) lend it with
//! [`TextField::swap_in`] / [`TextField::swap_out`]; undo edits are validated against the text
//! when applied, so a host that changed the text meanwhile only loses the stale steps.

pub mod boundary;
pub mod code;
mod history;
mod recall;
pub mod wrap;

#[cfg(test)]
mod tests;

use std::ops::Range;

pub use history::{Edit, EditKind};
use history::{History, applies_redo, applies_undo};
pub use recall::{Recall, RecallDir};

/// Single-line fields (picker queries) turn newlines into spaces; multi-line fields keep them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lines {
    Single,
    Multi,
}

/// Editing state of one text field.
#[derive(Clone, Debug)]
pub struct TextField {
    text: String,
    caret: usize,
    anchor: Option<usize>,
    preedit: String,
    goal_col: Option<usize>,
    history: History,
    lines: Lines,
    max_graphemes: usize,
    rev: u64,
    /// Edits waiting for a host that keeps its own history (see [`TextField::journal_edits`]).
    journal: Option<Vec<Edit>>,
}

impl Default for TextField {
    fn default() -> Self {
        Self::new(Lines::Multi)
    }
}

impl TextField {
    pub fn new(lines: Lines) -> Self {
        Self {
            text: String::new(),
            caret: 0,
            anchor: None,
            preedit: String::new(),
            goal_col: None,
            history: History::default(),
            lines,
            max_graphemes: usize::MAX,
            rev: 0,
            journal: None,
        }
    }

    /// Record later edits for the host instead of in this field's own undo stack: a host with
    /// one history for every way of editing collects them with [`Self::take_journal`]. The
    /// field's `undo` and `redo` then have nothing to do.
    pub fn journal_edits(&mut self) {
        if self.journal.is_none() {
            self.journal = Some(Vec::new());
            self.history.clear();
        }
    }

    /// The edits made since the last call, oldest first.
    pub fn take_journal(&mut self) -> Vec<Edit> {
        self.journal
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// A field holding `text` with the caret at its end.
    pub fn with_text(lines: Lines, text: &str) -> Self {
        let mut field = Self::new(lines);
        field.text = sanitize(text, lines);
        field.caret = field.text.len();
        field
    }

    /// Cap the text at `max` graphemes (inserts are cut to fit).
    #[must_use]
    pub fn with_limit(mut self, max: usize) -> Self {
        self.max_graphemes = max;
        self
    }

    // ---- queries ---------------------------------------------------------------------------

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Caret as a byte offset on a grapheme boundary.
    pub fn caret(&self) -> usize {
        self.caret
    }

    /// Caret as a grapheme index.
    pub fn caret_index(&self) -> usize {
        boundary::index_of_offset(&self.text, self.caret)
    }

    /// Selection anchor as a byte offset (`None` without a selection).
    pub fn anchor(&self) -> Option<usize> {
        self.anchor.filter(|anchor| *anchor != self.caret)
    }

    /// The selection anchor, but only when the field's caret is still at `caret`: a host that
    /// moved the caret behind the field's back (and so dropped the selection) gets `None`.
    pub fn anchor_if_caret_at(&self, caret: usize) -> Option<usize> {
        (self.caret == caret).then(|| self.anchor()).flatten()
    }

    /// Selected byte range, ordered.
    pub fn selection(&self) -> Option<Range<usize>> {
        let anchor = self.anchor()?;
        Some(anchor.min(self.caret)..anchor.max(self.caret))
    }

    pub fn has_selection(&self) -> bool {
        self.anchor().is_some()
    }

    pub fn selected_text(&self) -> Option<&str> {
        self.selection().and_then(|range| self.text.get(range))
    }

    pub fn preedit(&self) -> &str {
        &self.preedit
    }

    /// Zero-based logical line and grapheme column of the caret.
    pub fn line_col(&self) -> (usize, usize) {
        (
            boundary::line_of(&self.text, self.caret),
            boundary::column(&self.text, self.caret),
        )
    }

    /// Counter bumped by every change of the text (edits, undo/redo, `set_text`, a host swap
    /// that is not the identity). Lets a host detect "did that edit change anything".
    pub fn revision(&self) -> u64 {
        self.rev
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    // ---- lending the text to / from a host -------------------------------------------------

    /// Take `text` and `caret` from a host that owns the string. The selection survives only
    /// when the caret did not move behind the field's back.
    pub fn swap_in(&mut self, text: String, caret: usize) {
        self.text = text;
        let caret = boundary::floor(&self.text, caret);
        if caret != self.caret {
            self.anchor = None;
            self.goal_col = None;
            self.history.break_group();
        }
        self.caret = caret;
        if let Some(anchor) = self.anchor {
            let anchor = boundary::floor(&self.text, anchor);
            self.anchor = (anchor != self.caret).then_some(anchor);
        }
    }

    /// Hand the text and caret back to the host (the field is left empty until the next swap-in).
    pub fn swap_out(&mut self) -> (String, usize) {
        (std::mem::take(&mut self.text), self.caret)
    }

    /// Replace the whole text from outside (formatter, reload, send): no undo step, caret
    /// clamped, selection dropped.
    pub fn set_text(&mut self, text: &str) {
        self.rev += 1;
        self.text = sanitize(text, self.lines);
        self.caret = boundary::floor(&self.text, self.caret);
        self.anchor = None;
        self.goal_col = None;
        self.preedit.clear();
        self.history.break_group();
    }

    /// End the current typing run so the next edit is its own undo step.
    pub fn break_undo_group(&mut self) {
        self.history.break_group();
    }

    /// Forget undo/redo (new document, message sent).
    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    // ---- caret and selection ---------------------------------------------------------------

    /// Move the caret to byte `offset` (snapped to a grapheme boundary), extending the selection
    /// from the current caret when `extend` is set.
    pub fn move_to(&mut self, offset: usize, extend: bool) {
        let offset = boundary::floor(&self.text, offset);
        self.set_caret(offset, extend);
        self.goal_col = None;
    }

    fn set_caret(&mut self, offset: usize, extend: bool) {
        if extend {
            if self.anchor.is_none() {
                self.anchor = Some(self.caret);
            }
        } else {
            self.anchor = None;
        }
        self.caret = offset;
        if self.anchor == Some(self.caret) {
            self.anchor = None;
        }
        self.history.break_group();
    }

    /// Select `range` (anchor at its start, caret at its end).
    pub fn select(&mut self, range: Range<usize>) {
        let start = boundary::floor(&self.text, range.start);
        let end = boundary::floor(&self.text, range.end);
        self.anchor = (start != end).then_some(start);
        self.caret = end;
        self.goal_col = None;
        self.history.break_group();
    }

    pub fn select_all(&mut self) {
        self.select(0..self.text.len());
    }

    /// Drop the selection, leaving the caret where it is.
    pub fn collapse(&mut self) {
        self.anchor = None;
    }

    pub fn move_left(&mut self, extend: bool) {
        if !extend && let Some(range) = self.selection() {
            self.move_to(range.start, false);
            return;
        }
        self.move_to(boundary::prev(&self.text, self.caret), extend);
    }

    pub fn move_right(&mut self, extend: bool) {
        if !extend && let Some(range) = self.selection() {
            self.move_to(range.end, false);
            return;
        }
        self.move_to(boundary::next(&self.text, self.caret), extend);
    }

    pub fn move_word_left(&mut self, extend: bool) {
        self.move_to(boundary::word_left(&self.text, self.caret), extend);
    }

    pub fn move_word_right(&mut self, extend: bool) {
        self.move_to(boundary::word_right(&self.text, self.caret), extend);
    }

    /// Start of the logical line (Home / Cmd+Left in unwrapped text).
    pub fn move_line_start(&mut self, extend: bool) {
        self.move_to(boundary::line_start(&self.text, self.caret), extend);
    }

    pub fn move_line_end(&mut self, extend: bool) {
        self.move_to(boundary::line_end(&self.text, self.caret), extend);
    }

    pub fn move_doc_start(&mut self, extend: bool) {
        self.move_to(0, extend);
    }

    pub fn move_doc_end(&mut self, extend: bool) {
        self.move_to(self.text.len(), extend);
    }

    /// One logical line up keeping the sticky column. `false` (and no move) on the first line.
    pub fn move_up(&mut self, extend: bool) -> bool {
        let start = boundary::line_start(&self.text, self.caret);
        if start == 0 {
            return false;
        }
        let col = self
            .goal_col
            .unwrap_or_else(|| boundary::column(&self.text, self.caret));
        let prev_start = boundary::line_start(&self.text, start - 1);
        let target = boundary::at_column(&self.text, prev_start, col);
        self.set_caret(target, extend);
        self.goal_col = Some(col);
        true
    }

    /// One logical line down keeping the sticky column. `false` (and no move) on the last line.
    pub fn move_down(&mut self, extend: bool) -> bool {
        let Some(offset) = self.text[self.caret..].find('\n') else {
            return false;
        };
        let col = self
            .goal_col
            .unwrap_or_else(|| boundary::column(&self.text, self.caret));
        let next_start = self.caret + offset + 1;
        let target = boundary::at_column(&self.text, next_start, col);
        self.set_caret(target, extend);
        self.goal_col = Some(col);
        true
    }

    // ---- editing ---------------------------------------------------------------------------

    /// Insert (or paste) `text` at the caret, replacing the selection. Returns whether anything
    /// changed. CRLF/CR become LF, NUL and other control characters are dropped (tabs kept), and
    /// single-line fields turn newlines into spaces.
    pub fn insert(&mut self, text: &str) -> bool {
        self.insert_with(text, false)
    }

    fn insert_with(&mut self, text: &str, paste: bool) -> bool {
        let mut clean = sanitize(text, self.lines);
        self.preedit.clear();
        let selection = self.selection();
        // Counting graphemes walks the whole text; bytes bound graphemes from above, so only a
        // field that could actually overflow pays for the count.
        if self.max_graphemes != usize::MAX
            && self.text.len().saturating_add(clean.len()) > self.max_graphemes
        {
            let room = self.max_graphemes.saturating_sub(
                boundary::count(&self.text)
                    - selection
                        .as_ref()
                        .map_or(0, |range| boundary::count(&self.text[range.clone()])),
            );
            if boundary::count(&clean) > room {
                let end = boundary::offset_of_index(&clean, room);
                clean.truncate(end);
            }
        }
        if clean.is_empty() && selection.is_none() {
            return false;
        }
        let kind = match (&selection, single_grapheme(&clean)) {
            (None, Some(cluster)) if cluster != "\n" && !paste => EditKind::Type {
                space: cluster.chars().all(char::is_whitespace),
            },
            _ => EditKind::Other,
        };
        let range = selection.unwrap_or(self.caret..self.caret);
        self.replace(range, &clean, kind);
        true
    }

    pub fn insert_newline(&mut self) -> bool {
        if self.lines == Lines::Single {
            return false;
        }
        self.insert("\n")
    }

    pub fn backspace(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.caret == 0 {
            return false;
        }
        let start = boundary::prev(&self.text, self.caret);
        self.replace(start..self.caret, "", EditKind::DeleteBack);
        true
    }

    pub fn delete_forward(&mut self) -> bool {
        if self.delete_selection() {
            return true;
        }
        if self.caret >= self.text.len() {
            return false;
        }
        let end = boundary::next(&self.text, self.caret);
        self.replace(self.caret..end, "", EditKind::DeleteForward);
        true
    }

    pub fn delete_word_back(&mut self) -> bool {
        self.delete_to(boundary::word_left(&self.text, self.caret))
    }

    pub fn delete_word_forward(&mut self) -> bool {
        self.delete_to(boundary::word_right(&self.text, self.caret))
    }

    /// Cmd+Backspace in unwrapped text: delete back to the logical line start (the line break
    /// itself when the caret already is at the start).
    pub fn delete_to_line_start(&mut self) -> bool {
        let start = boundary::line_start(&self.text, self.caret);
        let target = if start == self.caret {
            boundary::prev(&self.text, self.caret)
        } else {
            start
        };
        self.delete_to(target)
    }

    pub fn delete_to_line_end(&mut self) -> bool {
        let end = boundary::line_end(&self.text, self.caret);
        let target = if end == self.caret {
            boundary::next(&self.text, self.caret)
        } else {
            end
        };
        self.delete_to(target)
    }

    /// Delete from the caret to `offset` (or the selection when there is one).
    pub fn delete_to(&mut self, offset: usize) -> bool {
        if self.delete_selection() {
            return true;
        }
        let offset = boundary::floor(&self.text, offset);
        if offset == self.caret {
            return false;
        }
        let range = offset.min(self.caret)..offset.max(self.caret);
        self.replace(range, "", EditKind::Other);
        true
    }

    /// Delete the selection (no-op without one).
    pub fn delete_selection(&mut self) -> bool {
        let Some(range) = self.selection() else {
            return false;
        };
        self.replace(range, "", EditKind::Other);
        true
    }

    /// Replace the whole text as one undoable step (formatter output), keeping the caret near
    /// where it was. `false` when the text is unchanged.
    pub fn replace_all(&mut self, text: &str) -> bool {
        if text == self.text {
            return false;
        }
        let caret = self.caret;
        let end = self.text.len();
        self.replace(0..end, text, EditKind::Other);
        self.caret = boundary::floor(&self.text, caret);
        true
    }

    /// Cut: the selected text, removed. `None` without a selection.
    pub fn cut(&mut self) -> Option<String> {
        let range = self.selection()?;
        let cut = self.text.get(range.clone())?.to_owned();
        self.replace(range, "", EditKind::Other);
        Some(cut)
    }

    /// Copy: the selected text. `None` without a selection.
    pub fn copy(&self) -> Option<&str> {
        self.selected_text()
    }

    /// Paste is [`Self::insert`] as its own undo step (never merged into typing).
    pub fn paste(&mut self, text: &str) -> bool {
        self.insert_with(text, true)
    }

    /// Set (or clear, with an empty string) the IME preedit shown at the caret.
    pub fn set_preedit(&mut self, preedit: &str) {
        self.preedit.clear();
        self.preedit.push_str(preedit);
    }

    // ---- undo / redo -----------------------------------------------------------------------

    pub fn undo(&mut self) -> bool {
        let Some(edit) = self.history.pop_undo() else {
            return false;
        };
        if !applies_undo(&self.text, &edit) {
            self.history.clear();
            return false;
        }
        let end = edit.at + edit.inserted.len();
        self.rev += 1;
        self.text.replace_range(edit.at..end, &edit.removed);
        self.caret = boundary::floor(&self.text, edit.caret_before);
        self.anchor = edit
            .anchor_before
            .map(|anchor| boundary::floor(&self.text, anchor))
            .filter(|anchor| *anchor != self.caret);
        self.goal_col = None;
        self.preedit.clear();
        self.history.push_redo(edit);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(edit) = self.history.pop_redo() else {
            return false;
        };
        if !applies_redo(&self.text, &edit) {
            self.history.clear();
            return false;
        }
        let end = edit.at + edit.removed.len();
        self.rev += 1;
        self.text.replace_range(edit.at..end, &edit.inserted);
        self.caret = boundary::floor(&self.text, edit.caret_after);
        self.anchor = None;
        self.goal_col = None;
        self.preedit.clear();
        self.history.push_undo(edit);
        true
    }

    // ---- internals -------------------------------------------------------------------------

    fn replace(&mut self, range: Range<usize>, with: &str, kind: EditKind) {
        self.rev += 1;
        let removed = self.text[range.clone()].to_owned();
        let before = (self.caret, self.anchor);
        self.text.replace_range(range.clone(), with);
        self.caret = range.start + with.len();
        self.anchor = None;
        self.goal_col = None;
        let edit = Edit::new(
            range.start,
            removed,
            with.to_owned(),
            before,
            self.caret,
            kind,
        );
        match self.journal.as_mut() {
            Some(journal) => journal.push(edit),
            None => self.history.record(edit),
        }
    }
}

fn single_grapheme(text: &str) -> Option<&str> {
    let mut clusters = unicode_segmentation::UnicodeSegmentation::graphemes(text, true);
    let first = clusters.next()?;
    clusters.next().is_none().then_some(first)
}

/// Normalise pasted or typed text for a field.
pub fn sanitize(text: &str, lines: Lines) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push(if lines == Lines::Multi { '\n' } else { ' ' });
            }
            '\n' => out.push(if lines == Lines::Multi { '\n' } else { ' ' }),
            '\t' => out.push('\t'),
            ch if ch.is_control() => {}
            ch => out.push(ch),
        }
    }
    out
}
