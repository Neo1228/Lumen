//! The editing model behind [`crate::El::text_input`]: one line of text, a
//! caret and optional selection on grapheme-cluster boundaries, an IME
//! composition shown at the caret, and undo.
//!
//! Offsets are byte offsets that always rest on grapheme boundaries (a Hangul
//! syllable, a ZWJ emoji, `e` + combining accent or CRLF is one step). Nothing
//! here touches the clipboard or a font; the runtime wires those in.

use std::ops::Range;

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// Most snapshots the undo stack keeps.
const UNDO_LIMIT: usize = 100;
/// Bytes of snapshot text one history stack may retain (the newest snapshot
/// is always kept, so undoing a single huge edit still works).
const UNDO_BYTES_LIMIT: usize = 1 << 20;

/// An IME composition, shown at the caret but not yet part of the text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preedit {
    pub text: String,
    /// The IME's own cursor/highlight range inside `text` (byte offsets).
    pub cursor: Option<(usize, usize)>,
}

/// Caret motions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditKind {
    Typing,
    Deleting,
    Other,
}

#[derive(Clone, Debug)]
struct Snapshot {
    text: String,
    caret: usize,
    anchor: usize,
}

/// Drop oldest snapshots until the stack's text fits the byte budget (keeping
/// at least the newest, so one huge edit is still one undo step).
fn trim_history(stack: &mut Vec<Snapshot>) {
    let mut bytes: usize = stack.iter().map(|snapshot| snapshot.text.len()).sum();
    let mut drop = 0;
    while bytes > UNDO_BYTES_LIMIT && stack.len() - drop > 1 {
        bytes -= stack[drop].text.len();
        drop += 1;
    }
    if drop > 0 {
        stack.drain(..drop);
    }
}

/// One line of editable text.
#[derive(Clone, Debug, Default)]
pub struct TextField {
    text: String,
    caret: usize,
    anchor: usize,
    preedit: Option<Preedit>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last_edit: Option<EditKind>,
}

fn prev_boundary(text: &str, from: usize) -> usize {
    GraphemeCursor::new(from, text.len(), true)
        .prev_boundary(text, 0)
        .ok()
        .flatten()
        .unwrap_or(0)
}

fn next_boundary(text: &str, from: usize) -> usize {
    GraphemeCursor::new(from, text.len(), true)
        .next_boundary(text, 0)
        .ok()
        .flatten()
        .unwrap_or(text.len())
}

fn is_word(segment: &str) -> bool {
    segment.chars().any(char::is_alphanumeric)
}

/// Start of the word before `from` (skipping separators).
fn word_left(text: &str, from: usize) -> usize {
    text.split_word_bound_indices()
        .filter(|(start, segment)| *start < from && is_word(segment))
        .map(|(start, _)| start)
        .next_back()
        .unwrap_or(0)
}

/// End of the word after `from` (skipping separators).
fn word_right(text: &str, from: usize) -> usize {
    text.split_word_bound_indices()
        .filter(|(start, segment)| start + segment.len() > from && is_word(segment))
        .map(|(start, segment)| start + segment.len())
        .next()
        .unwrap_or(text.len())
}

/// Single-line text: line breaks become spaces, tabs and other control
/// characters are dropped (a pasted block never injects a newline).
fn sanitize(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push(' ');
            }
            '\n' | '\u{2028}' | '\u{2029}' => out.push(' '),
            '\t' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

impl TextField {
    /// A field holding `text` as one line (line breaks become spaces, other control
    /// characters are dropped) with the caret at the end.
    #[must_use]
    pub fn new(text: &str) -> Self {
        let text = sanitize(text);
        let end = text.len();
        Self {
            text,
            caret: end,
            anchor: end,
            ..Self::default()
        }
    }

    /// The current text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The caret (the moving end of the selection).
    #[must_use]
    pub const fn caret(&self) -> usize {
        self.caret
    }

    /// The fixed end of the selection (equal to the caret without one).
    #[must_use]
    pub const fn anchor(&self) -> usize {
        self.anchor
    }

    /// Selected byte range (empty without a selection).
    #[must_use]
    pub fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    /// Whether any text is selected.
    #[must_use]
    pub const fn has_selection(&self) -> bool {
        self.caret != self.anchor
    }

    /// The selected text, if any.
    #[must_use]
    pub fn selected_text(&self) -> Option<&str> {
        self.has_selection().then(|| &self.text[self.selection()])
    }

    /// The IME composition in progress, if any.
    #[must_use]
    pub const fn preedit(&self) -> Option<&Preedit> {
        self.preedit.as_ref()
    }

    /// The text as shown: the composition sits at the caret. Returns the shown
    /// string and the byte range the composition occupies in it.
    #[must_use]
    pub fn composed(&self) -> (String, Option<Range<usize>>) {
        match &self.preedit {
            Some(pre) => {
                let at = self.selection().start;
                let mut shown = String::with_capacity(self.text.len() + pre.text.len());
                shown.push_str(&self.text[..at]);
                shown.push_str(&pre.text);
                shown.push_str(&self.text[at..]);
                (shown, Some(at..at + pre.text.len()))
            }
            None => (self.text.clone(), None),
        }
    }

    /// Byte offset of the visible caret inside [`TextField::composed`]: the end
    /// of the IME cursor while composing, else the caret.
    #[must_use]
    pub fn composed_caret(&self) -> usize {
        match &self.preedit {
            Some(pre) => {
                let at = self.selection().start;
                let within = pre
                    .cursor
                    .map_or(pre.text.len(), |(_, end)| end.min(pre.text.len()));
                at + within
            }
            None => self.caret,
        }
    }

    /// Replace the whole text (the app changed the value). Resets selection,
    /// composition and history.
    pub fn set_text(&mut self, text: &str) {
        self.text = sanitize(text);
        self.caret = self.text.len();
        self.anchor = self.caret;
        self.preedit = None;
        self.undo.clear();
        self.redo.clear();
        self.last_edit = None;
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: self.text.clone(),
            caret: self.caret,
            anchor: self.anchor,
        }
    }

    fn remember(&mut self, kind: EditKind) {
        // Consecutive typing (or deleting) is one undo step.
        let coalesce =
            kind != EditKind::Other && self.last_edit == Some(kind) && !self.undo.is_empty();
        if !coalesce {
            if self.undo.len() == UNDO_LIMIT {
                self.undo.remove(0);
            }
            self.undo.push(self.snapshot());
            trim_history(&mut self.undo);
        }
        self.redo.clear();
        self.last_edit = Some(kind);
    }

    fn splice(&mut self, range: Range<usize>, with: &str, kind: EditKind) {
        self.remember(kind);
        self.text.replace_range(range.clone(), with);
        self.caret = range.start + with.len();
        self.anchor = self.caret;
    }

    /// Replace the selection (or insert at the caret) with `input`. Returns
    /// whether the text changed.
    pub fn insert(&mut self, input: &str) -> bool {
        self.preedit = None;
        let clean = sanitize(input);
        if clean.is_empty() && !self.has_selection() {
            return false;
        }
        self.splice(self.selection(), &clean, EditKind::Typing);
        true
    }

    /// Delete the selection, else one grapheme (or one word) before the caret.
    pub fn backspace(&mut self, word: bool) -> bool {
        self.delete_towards(false, word)
    }

    /// Delete the selection, else one grapheme (or one word) after the caret.
    pub fn delete(&mut self, word: bool) -> bool {
        self.delete_towards(true, word)
    }

    fn delete_towards(&mut self, forward: bool, word: bool) -> bool {
        if self.has_selection() {
            self.splice(self.selection(), "", EditKind::Other);
            return true;
        }
        let range = if forward {
            let end = if word {
                word_right(&self.text, self.caret)
            } else {
                next_boundary(&self.text, self.caret)
            };
            self.caret..end
        } else {
            let start = if word {
                word_left(&self.text, self.caret)
            } else {
                prev_boundary(&self.text, self.caret)
            };
            start..self.caret
        };
        if range.is_empty() {
            return false;
        }
        self.splice(
            range,
            "",
            if word {
                EditKind::Other
            } else {
                EditKind::Deleting
            },
        );
        true
    }

    /// Delete from the caret to the start (or end) of the line.
    pub fn delete_to_edge(&mut self, forward: bool) -> bool {
        if self.has_selection() {
            self.splice(self.selection(), "", EditKind::Other);
            return true;
        }
        let range = if forward {
            self.caret..self.text.len()
        } else {
            0..self.caret
        };
        if range.is_empty() {
            return false;
        }
        self.splice(range, "", EditKind::Other);
        true
    }

    /// Move the caret; with `extend` the anchor stays and a selection grows.
    pub fn move_caret(&mut self, motion: Motion, extend: bool) {
        if !extend && self.has_selection() && matches!(motion, Motion::Left | Motion::Right) {
            let range = self.selection();
            self.caret = if motion == Motion::Left {
                range.start
            } else {
                range.end
            };
            self.anchor = self.caret;
            self.last_edit = None;
            return;
        }
        let target = match motion {
            Motion::Left => prev_boundary(&self.text, self.caret),
            Motion::Right => next_boundary(&self.text, self.caret),
            Motion::WordLeft => word_left(&self.text, self.caret),
            Motion::WordRight => word_right(&self.text, self.caret),
            Motion::Home => 0,
            Motion::End => self.text.len(),
        };
        self.place_caret(target, extend);
    }

    /// Put the caret at `offset` (snapped to a grapheme boundary).
    pub fn place_caret(&mut self, offset: usize, extend: bool) {
        let offset = self.snap(offset);
        self.caret = offset;
        if !extend {
            self.anchor = offset;
        }
        self.last_edit = None;
    }

    fn snap(&self, offset: usize) -> usize {
        let offset = offset.min(self.text.len());
        if self.text.is_char_boundary(offset)
            && GraphemeCursor::new(offset, self.text.len(), true)
                .is_boundary(&self.text, 0)
                .unwrap_or(true)
        {
            offset
        } else {
            prev_boundary(&self.text, offset)
        }
    }

    /// Select the whole text and end any composition.
    pub const fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.text.len();
        self.last_edit = None;
    }

    /// Select the word under `offset` (or the separator run when between words).
    pub fn select_word_at(&mut self, offset: usize) {
        let offset = self.snap(offset);
        let found = self
            .text
            .split_word_bound_indices()
            .find(|(start, segment)| offset >= *start && offset < start + segment.len())
            .map(|(start, segment)| start..start + segment.len());
        let range = found.unwrap_or(offset..offset);
        self.anchor = range.start;
        self.caret = range.end;
        self.last_edit = None;
    }

    /// Cut the selection out. Returns the removed text.
    pub fn cut(&mut self) -> Option<String> {
        let selected = self.selected_text()?.to_owned();
        self.splice(self.selection(), "", EditKind::Other);
        Some(selected)
    }

    /// Replace `range` with `with` (drag-and-drop moves). Returns the caret.
    pub fn replace_range(&mut self, range: Range<usize>, with: &str) -> usize {
        self.preedit = None;
        let clean = sanitize(with);
        let (start, end) = (self.snap(range.start), self.snap(range.end));
        self.splice(start..end.max(start), &clean, EditKind::Other);
        self.caret
    }

    /// Select `range` (anchor at its start, caret at its end).
    pub fn select_range(&mut self, range: Range<usize>) {
        self.anchor = self.snap(range.start);
        self.caret = self.snap(range.end).max(self.anchor);
        self.last_edit = None;
    }

    /// Move (or, with `copy`, duplicate) `range` so it starts at `to`, where
    /// `to` is an offset in the text before the move. The moved text ends up
    /// selected. One undo step. Returns false when `to` lies inside `range`
    /// (a move onto itself) or the range is empty.
    pub fn move_text(&mut self, range: Range<usize>, to: usize, copy: bool) -> bool {
        self.preedit = None;
        let (start, end) = (self.snap(range.start), self.snap(range.end));
        let to = self.snap(to);
        if start >= end || (to >= start && to <= end) {
            return false;
        }
        let moved = self.text[start..end].to_owned();
        self.remember(EditKind::Other);
        let at = if copy {
            self.text.insert_str(to, &moved);
            to
        } else {
            self.text.replace_range(start..end, "");
            let at = if to > end { to - moved.len() } else { to };
            self.text.insert_str(at, &moved);
            at
        };
        self.anchor = at;
        self.caret = at + moved.len();
        true
    }

    /// Show an IME composition at the caret. An existing selection is removed
    /// when the composition starts (typing replaces the selection).
    /// Returns whether the committed text changed.
    pub fn set_preedit(&mut self, text: &str, cursor: Option<(usize, usize)>) -> bool {
        if text.is_empty() {
            self.preedit = None;
            return false;
        }
        let mut changed = false;
        if self.preedit.is_none() && self.has_selection() {
            self.splice(self.selection(), "", EditKind::Other);
            changed = true;
        }
        let text = sanitize(text);
        let cursor = cursor
            .filter(|(from, to)| from <= to && *to <= text.len())
            .filter(|(from, to)| text.is_char_boundary(*from) && text.is_char_boundary(*to));
        self.preedit = Some(Preedit { text, cursor });
        changed
    }

    /// Drop the composition without inserting it (IME cancelled or lost).
    pub fn clear_preedit(&mut self) {
        self.preedit = None;
    }

    /// The IME finished: `text` replaces the composition. Returns whether the text changed.
    pub fn commit(&mut self, text: &str) -> bool {
        self.insert(text)
    }

    /// Undo the last edit group. Returns whether anything changed.
    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.snapshot());
        trim_history(&mut self.redo);
        self.restore(previous);
        true
    }

    /// Redo the last undone edit group. Returns whether anything changed.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(self.snapshot());
        trim_history(&mut self.undo);
        self.restore(next);
        true
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.text = snapshot.text;
        self.caret = snapshot.caret;
        self.anchor = snapshot.anchor;
        self.preedit = None;
        self.last_edit = None;
    }

    #[cfg(test)]
    pub(super) fn undo_bytes(&self) -> usize {
        self.undo.iter().map(|snapshot| snapshot.text.len()).sum()
    }
}

#[cfg(test)]
mod tests;
