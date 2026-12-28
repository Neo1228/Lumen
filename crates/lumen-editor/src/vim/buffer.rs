//! The text a Vim engine edits: a string with a cursor, marks and an edit journal.
//!
//! Every mutation goes through [`Buffer::replace`], which keeps marks on their text and records
//! the edit so the engine can undo a whole command as one step, in the [`History`] the buffer
//! shares with every other way of editing it. Lines end with `\n`; a text that
//! ends in `\n` has no extra last line (Vim's "file ends with a newline"), though the cursor may
//! still be placed at the very end while Insert mode is active.

use std::collections::HashMap;
use std::ops::Range;

use lumen_core::textfield::boundary;

use crate::transaction::{History, Splice};

pub use crate::transaction::Change as Edit;

/// Most entries the jump list and the change list keep (Vim's `JUMPLISTSIZE`).
const LIST_SIZE: usize = 100;

/// Marks by name, the jump list and the change list: byte offsets that follow the text as it
/// changes.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    named: HashMap<char, usize>,
    /// Positions `CTRL-O` / `CTRL-I` walk (`:help jumplist`), oldest first.
    jumps: Vec<usize>,
    /// The entry the next `CTRL-O` / `CTRL-I` is measured from; `jumps.len()` when none is.
    jump_at: usize,
    /// Positions of changes, `g;` / `g,` (`:help changelist`), oldest first.
    changes: Vec<usize>,
    change_at: usize,
    /// `'>` of a linewise selection sits at the end of its line, wherever the text moves.
    pub(crate) gt_at_line_end: bool,
    pub(crate) folds: super::fold::Folds,
}

impl Marks {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn remove(&mut self, name: &char) {
        self.named.remove(name);
    }

    /// The named marks.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&char, &usize)> {
        self.named.iter()
    }
}

/// Text, cursor, marks and the journal of edits since the engine last drained it.
#[derive(Clone, Debug, Default)]
pub struct Buffer {
    pub text: String,
    /// Byte offset of the cursor (on a character; past the last one only in Insert mode).
    pub cursor: usize,
    pub(crate) marks: Marks,
    pub(crate) journal: Vec<Edit>,
    revision: u64,
    /// Undo and redo of this text. A host lending its own text moves its history in and out.
    pub history: History,
}

impl Splice for Buffer {
    fn content(&self) -> &str {
        &self.text
    }

    fn splice(&mut self, range: Range<usize>, with: &str) {
        self.replace(range, with);
    }
}

impl Marks {
    /// Every fold as (first line, last line, closed) for `text`, outermost first.
    pub fn folds(&self, text: &str) -> Vec<(usize, usize, bool)> {
        self.folds.report(|offset| boundary::line_of(text, offset))
    }

    /// Outermost closed folds as (first line, last line): what folds into one row.
    pub fn closed_folds(&self, text: &str) -> Vec<(usize, usize)> {
        self.folds
            .closed_lines(|offset| boundary::line_of(text, offset))
    }
}

impl Buffer {
    pub fn new(text: impl Into<String>, cursor: usize) -> Self {
        let text = text.into();
        let cursor = boundary::floor(&text, cursor);
        Self {
            text,
            cursor,
            marks: Marks::new(),
            journal: Vec::new(),
            revision: 0,
            history: History::default(),
        }
    }

    /// A buffer over a host's own text, keeping the marks the engine set earlier.
    pub fn from_parts(text: String, cursor: usize, marks: Marks) -> Self {
        let cursor = boundary::floor(&text, cursor);
        Self {
            text,
            cursor,
            marks,
            journal: Vec::new(),
            revision: 0,
            history: History::default(),
        }
    }

    /// Hand the text, cursor and marks back to the host.
    pub fn into_parts(self) -> (String, usize, Marks) {
        (self.text, self.cursor, self.marks)
    }

    /// Counter bumped by every [`Self::replace`]: tells a host whether a key changed the text.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Replace `range` with `with`, move marks, record the edit. The cursor is not touched.
    pub fn replace(&mut self, range: Range<usize>, with: &str) {
        let (start, end) = (
            range.start.min(self.text.len()),
            range.end.min(self.text.len()),
        );
        if start == end && with.is_empty() {
            return;
        }
        let removed = self.text[start..end].to_owned();
        self.revision += 1;
        let before = if start > 0 {
            self.line_start(start - 1)
        } else {
            0
        };
        // Whole lines taken away take their lowercase marks along (`:help mark-motions`).
        let whole_lines = with.is_empty()
            && removed.ends_with('\n')
            && (start == 0 || self.text.as_bytes()[start - 1] == b'\n');
        self.text.replace_range(start..end, with);
        self.marks
            .folds
            .adjust(start, end, with.len(), whole_lines, before);
        let shift = |offset: &mut usize| {
            if *offset >= end {
                *offset = *offset + with.len() - (end - start);
            } else if *offset > start {
                *offset = start.min(self.text.len());
            }
        };
        // Lines `:g` marked are lost with the line: deleted, or joined into the one above.
        let line_mark =
            |name: &char| name.is_ascii_lowercase() || ('\u{E000}'..='\u{F8FF}').contains(name);
        if whole_lines {
            self.marks
                .named
                .retain(|name, offset| !(line_mark(name) && (start..end).contains(offset)));
        } else if removed.contains('\n') {
            self.marks.named.retain(|name, offset| {
                let joined = ('\u{E000}'..='\u{F8FF}').contains(name)
                    && *offset > start
                    && *offset <= end
                    && removed.as_bytes().get(*offset - 1 - start) == Some(&b'\n');
                !joined
            });
        }
        self.marks.named.values_mut().for_each(shift);
        self.marks.jumps.iter_mut().for_each(shift);
        self.marks.changes.iter_mut().for_each(shift);
        self.journal.push(Edit {
            at: start,
            removed,
            inserted: with.to_owned(),
        });
    }

    pub fn insert(&mut self, at: usize, with: &str) {
        self.replace(at..at, with);
    }

    pub fn delete(&mut self, range: Range<usize>) {
        self.replace(range, "");
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn char_at(&self, offset: usize) -> Option<char> {
        self.text.get(offset..)?.chars().next()
    }

    pub fn char_before(&self, offset: usize) -> Option<char> {
        self.text.get(..offset)?.chars().next_back()
    }

    /// Offset of the first byte of the line holding `offset`.
    pub fn line_start(&self, offset: usize) -> usize {
        let offset = offset.min(self.text.len());
        self.text.as_bytes()[..offset]
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |at| at + 1)
    }

    /// Offset of the `\n` ending the line holding `offset` (the text length on the last line).
    pub fn line_end(&self, offset: usize) -> usize {
        let offset = offset.min(self.text.len());
        self.text.as_bytes()[offset..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(self.text.len(), |at| offset + at)
    }

    /// Offset just past the line break ending the line holding `offset` (the text length on the
    /// last line).
    pub fn after_line(&self, offset: usize) -> usize {
        (self.line_end(offset) + 1).min(self.len())
    }

    /// Zero-based number of the line holding `offset`.
    pub fn line_of(&self, offset: usize) -> usize {
        let offset = offset.min(self.text.len());
        self.text.as_bytes()[..offset]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count()
    }

    /// Number of lines (an empty text has one).
    pub fn line_count(&self) -> usize {
        if self.text.is_empty() {
            return 1;
        }
        let breaks = self.text.bytes().filter(|byte| *byte == b'\n').count();
        breaks + usize::from(!self.text.ends_with('\n'))
    }

    /// Offset where line `line` starts, clamped to the last line.
    pub fn offset_of_line(&self, line: usize) -> usize {
        let last = self.last_line_start();
        let mut offset = 0;
        for _ in 0..line {
            if offset >= last {
                return last;
            }
            offset = self.line_end(offset) + 1;
        }
        offset.min(last)
    }

    /// Start offset of the last line.
    pub fn last_line_start(&self) -> usize {
        let trimmed = self.text.strip_suffix('\n').unwrap_or(&self.text);
        trimmed.rfind('\n').map_or(0, |at| at + 1)
    }

    /// Offset of the first non-blank character of the line starting at `start`.
    pub fn first_nonblank(&self, start: usize) -> usize {
        let end = self.line_end(start);
        let line = &self.text[start..end];
        start + line.len() - line.trim_start_matches([' ', '\t']).len()
    }

    /// Character column (not display column) of `offset`.
    pub fn column(&self, offset: usize) -> usize {
        let start = self.line_start(offset);
        self.text[start..offset.min(self.text.len())]
            .chars()
            .count()
    }

    /// Offset of character column `column` on the line starting at `start`, clamped to the line.
    pub fn at_column(&self, start: usize, column: usize) -> usize {
        let end = self.line_end(start);
        self.text[start..end]
            .char_indices()
            .nth(column)
            .map_or(end, |(at, _)| start + at)
    }

    /// The text of the line starting at `start`, without its `\n`.
    pub fn line_text(&self, start: usize) -> &str {
        &self.text[start..self.line_end(start)]
    }

    /// Offset of the last character of the line holding `offset` (its start when empty).
    pub fn last_char_of_line(&self, offset: usize) -> usize {
        let start = self.line_start(offset);
        let end = self.line_end(offset);
        if end == start {
            start
        } else {
            boundary::prev(&self.text, end).max(start)
        }
    }

    /// Offset of the character after the one at `offset` (the text length at the end).
    pub fn next_offset(&self, offset: usize) -> usize {
        boundary::next(&self.text, offset)
    }

    pub fn prev_offset(&self, offset: usize) -> usize {
        boundary::prev(&self.text, offset)
    }

    /// Put the cursor where Normal mode may rest: on a character, never on the `\n`, and not on
    /// the empty slot after a final newline.
    pub fn clamp_normal(&mut self) {
        let mut at = boundary::floor(&self.text, self.cursor.min(self.text.len()));
        if at >= self.text.len() && !self.text.is_empty() {
            at = self.prev_offset(self.text.len());
            if self.text.ends_with('\n') {
                // The slot after the final newline is not a line: rest on the last real one.
                at = self.last_char_of_line(at);
            }
        }
        if self.char_at(at) == Some('\n') && at > self.line_start(at) {
            at = self.prev_offset(at);
        }
        self.cursor = at;
    }

    /// Lines (by start offset) that `range` touches, first to last.
    pub fn line_starts_in(&self, range: Range<usize>) -> Vec<usize> {
        let last = if range.end > range.start {
            self.line_start(range.end - 1)
        } else {
            self.line_start(range.start)
        };
        let mut starts = Vec::new();
        let mut at = self.line_start(range.start);
        loop {
            starts.push(at);
            if at >= last {
                break;
            }
            at = self.line_end(at) + 1;
            if at > self.text.len() {
                break;
            }
        }
        starts
    }

    pub fn set_mark(&mut self, name: char, offset: usize) {
        self.marks.named.insert(name, offset.min(self.text.len()));
    }

    pub fn mark(&self, name: char) -> Option<usize> {
        self.marks.named.get(&name).copied()
    }

    pub fn clear_mark(&mut self, name: char) {
        self.marks.named.remove(&name);
    }

    /// Remember `at` as the place a jump starts from: the `'` mark and a jump-list entry
    /// (Vim's `setpcmark`).
    pub fn set_pcmark(&mut self, at: usize) {
        let at = at.min(self.text.len());
        self.set_mark('\'', at);
        self.marks.jumps.push(at);
        if self.marks.jumps.len() > LIST_SIZE {
            self.marks.jumps.remove(0);
        }
        self.marks.jump_at = self.marks.jumps.len();
    }

    /// A position left past the last line (its lines were deleted) rests at the start of the last
    /// line, where Vim's line-based marks end up.
    pub(crate) fn settle(&self, at: usize) -> usize {
        if at >= self.text.len() && self.text.ends_with('\n') {
            self.last_line_start()
        } else {
            at
        }
    }

    /// Drop jump-list entries whose line a later entry shares (Vim's `cleanup_jumplist`).
    fn clean_jumps(&mut self) {
        let lines: Vec<usize> = self
            .marks
            .jumps
            .iter()
            .map(|at| self.line_of(*at))
            .collect();
        let mut kept = Vec::with_capacity(lines.len());
        let mut at = self.marks.jump_at;
        for (i, offset) in self.marks.jumps.iter().enumerate() {
            if i == self.marks.jump_at {
                at = kept.len();
            }
            if !lines[i + 1..].contains(&lines[i]) {
                kept.push(*offset);
            }
        }
        if self.marks.jump_at >= self.marks.jumps.len() {
            at = kept.len();
        }
        self.marks.jumps = kept;
        self.marks.jump_at = at;
    }

    /// `CTRL-O` (negative) / `CTRL-I` (positive): the jump-list position `count` entries away,
    /// `None` when the list ends there. The first step back from the end keeps the cursor
    /// position, so `CTRL-I` can return to it.
    pub fn jump_by(&mut self, count: isize) -> Option<usize> {
        self.clean_jumps();
        if self.marks.jumps.is_empty() {
            return None;
        }
        let len = self.marks.jumps.len() as isize;
        let target = self.marks.jump_at as isize + count;
        if target < 0 || target >= len {
            return None;
        }
        if self.marks.jump_at == self.marks.jumps.len() {
            self.set_pcmark(self.cursor);
            self.marks.jump_at -= 1;
            if (self.marks.jump_at as isize) + count < 0 {
                return None;
            }
        }
        self.marks.jump_at = (self.marks.jump_at as isize + count) as usize;
        self.marks
            .jumps
            .get(self.marks.jump_at)
            .map(|at| self.settle(*at))
    }

    /// Record a change at `at`: a new change-list entry unless the last one is on the same line
    /// (and for a new undoable change; `new_change` says so), and the `.` mark either way.
    pub fn note_change(&mut self, at: usize, new_change: bool) {
        let at = at.min(self.text.len());
        self.set_mark('.', at);
        let line = self.line_of(at);
        let col = self.column(at);
        let add = self.marks.changes.last().is_none_or(|last| {
            let (last_line, last_col) = (self.line_of(*last), self.column(*last));
            new_change && (last_line != line || last_col + 79 < col || col + 79 < last_col)
        });
        if add {
            self.marks.changes.push(at);
            if self.marks.changes.len() > LIST_SIZE {
                self.marks.changes.remove(0);
            }
        } else if let Some(last) = self.marks.changes.last_mut() {
            *last = at;
        }
        self.marks.change_at = self.marks.changes.len();
    }

    /// `g;` (negative) / `g,` (positive): the change-list position `count` entries away, as far
    /// as the list goes; `None` when already at that end.
    pub fn change_by(&mut self, count: isize) -> Option<usize> {
        let len = self.marks.changes.len() as isize;
        if len == 0 {
            return None;
        }
        let at = self.marks.change_at as isize;
        let target = if at + count < 0 {
            if at == 0 {
                return None;
            }
            0
        } else if at + count >= len {
            if at == len - 1 {
                return None;
            }
            len - 1
        } else {
            at + count
        };
        self.marks.change_at = target as usize;
        self.marks
            .changes
            .get(self.marks.change_at)
            .map(|at| self.settle(*at))
    }

    /// Take the edits recorded since the last call.
    pub fn drain_journal(&mut self) -> Vec<Edit> {
        std::mem::take(&mut self.journal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_follow_the_final_newline_rule() {
        let buf = Buffer::new("a\nbb\n", 0);
        assert_eq!(buf.line_count(), 2);
        assert_eq!(buf.last_line_start(), 2);
        assert_eq!(Buffer::new("a\nbb", 0).line_count(), 2);
        assert_eq!(Buffer::new("", 0).line_count(), 1);
        assert_eq!(buf.offset_of_line(1), 2);
        assert_eq!(buf.offset_of_line(9), 2, "clamped to the last line");
    }

    #[test]
    fn replace_moves_marks_and_journals() {
        let mut buf = Buffer::new("abcdef", 0);
        buf.set_mark('a', 4);
        buf.set_mark('b', 2);
        buf.replace(1..3, "XYZ");
        assert_eq!(buf.text, "aXYZdef");
        assert_eq!(buf.mark('a'), Some(5), "after the edit: shifted");
        assert_eq!(
            buf.mark('b'),
            Some(1),
            "inside the edit: clamps to its start"
        );
        assert_eq!(buf.drain_journal().len(), 1);
        assert!(buf.drain_journal().is_empty());
    }

    #[test]
    fn clamp_normal_keeps_the_cursor_on_a_character() {
        let mut buf = Buffer::new("ab\ncd\n", 5);
        buf.clamp_normal();
        assert_eq!(
            buf.cursor, 4,
            "the slot after the final newline is not a line: rest on the last character"
        );
        buf.cursor = 2;
        buf.clamp_normal();
        assert_eq!(buf.cursor, 1, "never on the newline of a non-empty line");
        let mut empty = Buffer::new("a\n\nb", 2);
        empty.clamp_normal();
        assert_eq!(
            empty.cursor, 2,
            "an empty line keeps the cursor on its newline"
        );
    }

    #[test]
    fn columns_count_characters() {
        let buf = Buffer::new("é😀x\nz", 0);
        assert_eq!(buf.column(buf.text.find('x').unwrap_or(0)), 2);
        assert_eq!(buf.at_column(0, 2), buf.text.find('x').unwrap_or(0));
        assert_eq!(buf.at_column(0, 99), buf.line_end(0));
    }
}
