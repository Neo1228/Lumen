//! The one edit-transaction type of an editor buffer and the undo/redo history built from it.
//!
//! Typing, multi-cursor edits, formatter output and Vim commands all land here as a
//! [`Transaction`]: the replacements made, in the order they were made, and the carets before and
//! after. The history belongs to the buffer, so it follows the buffer between tabs and is the
//! same whichever way of editing is on.

use std::collections::VecDeque;
use std::ops::Range;

use lumen_core::textfield::{Edit as FieldEdit, EditKind};
use unicode_segmentation::UnicodeSegmentation;

/// Most undo steps one buffer keeps.
const MAX_STEPS: usize = 500;
/// Most removed and inserted bytes the undo steps of one buffer keep. The newest step always
/// stays undoable.
const MAX_BYTES: usize = 16 * 1024 * 1024;

/// One replacement: `removed` was at `at`, `inserted` is there now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub at: usize,
    pub removed: String,
    pub inserted: String,
}

impl Change {
    fn bytes(&self) -> usize {
        self.removed.len() + self.inserted.len()
    }

    /// Take in `next` when it carries straight on from this change, so that an Insert session is
    /// a few replacements and not one per key: each one moves the rest of a large file.
    fn extend(&mut self, next: &Self) -> bool {
        if self.removed.is_empty()
            && next.removed.is_empty()
            && next.at == self.at + self.inserted.len()
            // Undo tells whole inserted lines from text by the final line break.
            && self.inserted.ends_with('\n') == next.inserted.ends_with('\n')
        {
            self.inserted.push_str(&next.inserted);
            return true;
        }
        if !self.inserted.is_empty() || !next.inserted.is_empty() {
            return false;
        }
        if next.at + next.removed.len() == self.at {
            self.removed.insert_str(0, &next.removed);
            self.at = next.at;
        } else if next.at == self.at {
            self.removed.push_str(&next.removed);
        } else {
            return false;
        }
        true
    }
}

/// One caret and the far end of its selection, as byte offsets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caret {
    pub cursor: usize,
    pub anchor: Option<usize>,
}

impl Caret {
    #[must_use]
    pub fn at(cursor: usize) -> Self {
        Self {
            cursor,
            anchor: None,
        }
    }

    /// The selected bytes, ordered; `None` without a selection.
    #[must_use]
    pub fn selection(&self) -> Option<Range<usize>> {
        let anchor = self.anchor.filter(|anchor| *anchor != self.cursor)?;
        Some(anchor.min(self.cursor)..anchor.max(self.cursor))
    }
}

/// Every caret of a buffer: the primary one and the extra ones of a multi-cursor edit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Carets {
    pub primary: Caret,
    pub extra: Vec<Caret>,
}

impl From<Caret> for Carets {
    fn from(primary: Caret) -> Self {
        Self {
            primary,
            extra: Vec::new(),
        }
    }
}

/// Text a transaction can be taken out of and put back into.
pub trait Splice {
    fn content(&self) -> &str;
    fn splice(&mut self, range: Range<usize>, with: &str);
}

impl Splice for String {
    fn content(&self) -> &str {
        self
    }

    fn splice(&mut self, range: Range<usize>, with: &str) {
        self.replace_range(range, with);
    }
}

/// One undo step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transaction {
    /// The replacements in the order they were made; each offset refers to the text left by the
    /// ones before it.
    pub changes: Vec<Change>,
    pub before: Carets,
    pub after: Carets,
    /// What made it; consecutive typing or deleting of one kind merges into one step.
    kind: EditKind,
}

impl Transaction {
    #[must_use]
    pub fn new(changes: Vec<Change>, before: Carets, after: Carets) -> Self {
        Self {
            changes,
            before,
            after,
            kind: EditKind::Other,
        }
    }

    /// Replace several non-overlapping ranges of `text` at once (one per cursor, one per match).
    /// The ranges refer to `text` as it is now; ranges that overlap an earlier one, or do not lie
    /// on character boundaries, are left out. `None` when nothing changed.
    pub fn replace_ranges(
        text: &mut String,
        mut edits: Vec<(Range<usize>, String)>,
        before: Carets,
        after: Carets,
    ) -> Option<Self> {
        edits.sort_by_key(|(range, _)| (range.start, range.end));
        let mut end = 0;
        edits.retain(|(range, with)| {
            let fits = range.start >= end
                && range.start <= range.end
                && text.get(range.clone()).is_some_and(|old| old != with);
            if fits {
                end = range.end;
            }
            fits
        });
        // Last range first, so the offsets of the ones still to do stay true.
        let changes: Vec<Change> = edits
            .into_iter()
            .rev()
            .map(|(range, inserted)| {
                let change = Change {
                    at: range.start,
                    removed: text[range.clone()].to_owned(),
                    inserted,
                };
                text.replace_range(range, &change.inserted);
                change
            })
            .collect();
        (!changes.is_empty()).then(|| Self::new(changes, before, after))
    }

    /// Lowest offset the step touched.
    #[must_use]
    pub fn first_at(&self) -> usize {
        self.changes
            .iter()
            .map(|change| change.at)
            .min()
            .unwrap_or(0)
    }

    /// Put the text back as it was before the step. `false`, with `target` untouched, when the
    /// text is not the one this step left (something else changed it).
    pub fn revert(&self, target: &mut impl Splice) -> bool {
        for (done, change) in self.changes.iter().rev().enumerate() {
            let range = change.at..change.at + change.inserted.len();
            if target.content().get(range.clone()) != Some(change.inserted.as_str()) {
                for back in &self.changes[self.changes.len() - done..] {
                    target.splice(back.at..back.at + back.removed.len(), &back.inserted);
                }
                return false;
            }
            target.splice(range, &change.removed);
        }
        true
    }

    /// Make the step again. `false`, with `target` untouched, when the text is not the one this
    /// step started from.
    pub fn reapply(&self, target: &mut impl Splice) -> bool {
        for (done, change) in self.changes.iter().enumerate() {
            let range = change.at..change.at + change.removed.len();
            if target.content().get(range.clone()) != Some(change.removed.as_str()) {
                for back in self.changes[..done].iter().rev() {
                    target.splice(back.at..back.at + back.inserted.len(), &back.removed);
                }
                return false;
            }
            target.splice(range, &change.inserted);
        }
        true
    }

    fn bytes(&self) -> usize {
        self.changes.iter().map(Change::bytes).sum()
    }

    /// Merge `next` into this step when the two are one run of typing or deleting.
    fn absorb(&mut self, next: &Self) -> bool {
        let ([last], [new]) = (self.changes.as_mut_slice(), next.changes.as_slice()) else {
            return false;
        };
        let merged = match (self.kind, next.kind) {
            (EditKind::Type { space: a }, EditKind::Type { space: b })
                if a == b
                    && last.removed.is_empty()
                    && new.removed.is_empty()
                    && new.at == last.at + last.inserted.len() =>
            {
                last.inserted.push_str(&new.inserted);
                true
            }
            (EditKind::DeleteBack, EditKind::DeleteBack)
                if last.inserted.is_empty()
                    && new.inserted.is_empty()
                    && new.at + new.removed.len() == last.at =>
            {
                last.removed.insert_str(0, &new.removed);
                last.at = new.at;
                true
            }
            (EditKind::DeleteForward, EditKind::DeleteForward)
                if last.inserted.is_empty() && new.inserted.is_empty() && new.at == last.at =>
            {
                last.removed.push_str(&new.removed);
                true
            }
            _ => false,
        };
        if merged {
            self.after = next.after.clone();
        }
        merged
    }
}

/// The undo and redo stacks of one buffer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    done: VecDeque<Transaction>,
    undone: Vec<Transaction>,
    /// A command still being made (a Vim operator, an Insert session).
    group: Option<Transaction>,
    /// The newest step may still take the next keystroke of its run.
    open: bool,
}

impl History {
    /// Forget everything (the buffer was replaced by another text).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Bytes of removed and inserted text the history holds.
    #[must_use]
    pub fn held_bytes(&self) -> usize {
        self.done
            .iter()
            .chain(&self.undone)
            .chain(&self.group)
            .map(Transaction::bytes)
            .sum()
    }

    /// End the current typing run: the next edit is its own step.
    pub fn break_run(&mut self) {
        self.open = false;
    }

    /// Number of steps `undo` can take back.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.done.len()
    }

    /// Record one finished step.
    pub fn record(&mut self, step: Transaction) {
        self.close_group();
        self.undone.clear();
        if self.open
            && let Some(last) = self.done.back_mut()
            && last.absorb(&step)
        {
            return;
        }
        self.open = step.kind != EditKind::Other;
        self.push_done(step);
    }

    /// Record an edit a text field made (typing, deleting, paste).
    pub fn record_field(&mut self, edit: FieldEdit) {
        let kind = match edit.kind {
            // A typed cluster is what merges; an inserted pair or a paste stands alone.
            EditKind::Type { space } if edit.inserted.graphemes(true).count() == 1 => {
                EditKind::Type { space }
            }
            EditKind::Type { .. } => EditKind::Other,
            other => other,
        };
        let before = Caret {
            cursor: edit.caret_before,
            anchor: edit.anchor_before,
        };
        let change = Change {
            at: edit.at,
            removed: edit.removed,
            inserted: edit.inserted,
        };
        let mut step = Transaction::new(
            vec![change],
            before.into(),
            Caret::at(edit.caret_after).into(),
        );
        step.kind = kind;
        self.record(step);
    }

    // ---- grouped commands (Vim) ----------------------------------------------------------------

    /// Whether a command is still collecting changes.
    #[must_use]
    pub fn group_open(&self) -> bool {
        self.group.is_some()
    }

    /// Add `changes` to the command being made, starting it at `cursor_before` if needed.
    pub fn extend_group(
        &mut self,
        cursor_before: usize,
        changes: impl IntoIterator<Item = Change>,
    ) {
        self.undone.clear();
        self.open = false;
        let group = self.group.get_or_insert_with(|| {
            Transaction::new(
                Vec::new(),
                Caret::at(cursor_before).into(),
                Caret::at(cursor_before).into(),
            )
        });
        for change in changes {
            if !group
                .changes
                .last_mut()
                .is_some_and(|last| last.extend(&change))
            {
                group.changes.push(change);
            }
        }
    }

    /// The command is complete: it becomes one step.
    pub fn close_group(&mut self) {
        if let Some(group) = self.group.take() {
            self.open = false;
            self.push_done(group);
        }
    }

    // ---- undo and redo -------------------------------------------------------------------------

    /// Take back the newest step, returning it (its `before` carets are where to go). `None` with
    /// nothing to undo; a history that no longer fits the text is dropped.
    pub fn undo(&mut self, target: &mut impl Splice) -> Option<Transaction> {
        self.close_group();
        self.open = false;
        let step = self.done.pop_back()?;
        if !step.revert(target) {
            self.clear();
            return None;
        }
        self.undone.push(step.clone());
        Some(step)
    }

    /// Make the newest undone step again, returning it.
    pub fn redo(&mut self, target: &mut impl Splice) -> Option<Transaction> {
        self.close_group();
        self.open = false;
        let step = self.undone.pop()?;
        if !step.reapply(target) {
            self.clear();
            return None;
        }
        self.done.push_back(step.clone());
        Some(step)
    }

    fn push_done(&mut self, step: Transaction) {
        self.done.push_back(step);
        let mut bytes: usize = self.done.iter().map(Transaction::bytes).sum();
        while self.done.len() > MAX_STEPS || (self.done.len() > 1 && bytes > MAX_BYTES) {
            if let Some(oldest) = self.done.pop_front() {
                bytes -= oldest.bytes();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(history: &mut History, text: &mut String, at: usize, ch: char) {
        let change = Change {
            at,
            removed: String::new(),
            inserted: ch.to_string(),
        };
        text.insert(at, ch);
        let mut step = Transaction::new(
            vec![change],
            Caret::at(at).into(),
            Caret::at(at + ch.len_utf8()).into(),
        );
        step.kind = EditKind::Type {
            space: ch.is_whitespace(),
        };
        history.record(step);
    }

    #[test]
    fn a_typing_run_is_one_step_and_redo_brings_it_back() {
        let (mut history, mut text) = (History::default(), String::from("ab"));
        typed(&mut history, &mut text, 1, 'x');
        typed(&mut history, &mut text, 2, 'y');
        assert_eq!(history.depth(), 1);
        let step = history.undo(&mut text).expect("one step");
        assert_eq!((text.as_str(), step.before.primary.cursor), ("ab", 1));
        history.redo(&mut text).expect("redo");
        assert_eq!(text, "axyb");
    }

    #[test]
    fn several_ranges_are_one_step_that_restores_every_caret() {
        let (mut history, mut text) = (History::default(), String::from("aa bb aa"));
        let before = Carets {
            primary: Caret::at(2),
            extra: vec![Caret::at(8)],
        };
        let step = Transaction::replace_ranges(
            &mut text,
            vec![(6..8, "c".to_owned()), (0..2, "long".to_owned())],
            before.clone(),
            Carets::default(),
        )
        .expect("changed");
        assert_eq!(text, "long bb c");
        history.record(step);
        let step = history.undo(&mut text).expect("undo");
        assert_eq!((text.as_str(), step.before), ("aa bb aa", before));
        history.redo(&mut text).expect("redo");
        assert_eq!(text, "long bb c");
    }

    #[test]
    fn overlapping_ranges_and_broken_boundaries_are_left_out() {
        let mut text = String::from("héllo");
        let step = Transaction::replace_ranges(
            &mut text,
            vec![
                (0..3, "a".to_owned()),
                (1..4, "b".to_owned()),
                (2..3, "c".to_owned()),
            ],
            Carets::default(),
            Carets::default(),
        )
        .expect("changed");
        assert_eq!((text.as_str(), step.changes.len()), ("allo", 1));
    }

    #[test]
    fn a_history_that_no_longer_fits_the_text_is_dropped_without_touching_it() {
        let (mut history, mut text) = (History::default(), String::from("one two"));
        let step = Transaction::replace_ranges(
            &mut text,
            vec![(0..3, "1".to_owned()), (4..7, "2".to_owned())],
            Carets::default(),
            Carets::default(),
        )
        .expect("changed");
        history.record(step);
        let mut other = String::from("? 2");
        assert!(history.undo(&mut other).is_none());
        assert_eq!(other, "? 2", "a partly fitting step leaves the text alone");
        assert_eq!(history.depth(), 0);
    }

    #[test]
    fn an_insert_session_is_kept_as_a_few_replacements() {
        let (mut history, mut text) = (History::default(), String::from("ab"));
        let change = |at: usize, removed: &str, inserted: &str| Change {
            at,
            removed: removed.to_owned(),
            inserted: inserted.to_owned(),
        };
        // Type "xyz" after "a", then take two back.
        let edits = [
            change(1, "", "x"),
            change(2, "", "y"),
            change(3, "", "z"),
            change(3, "z", ""),
            change(2, "y", ""),
        ];
        for edit in &edits {
            text.replace_range(edit.at..edit.at + edit.removed.len(), &edit.inserted);
        }
        history.extend_group(1, edits);
        let step = history.undo(&mut text).expect("the session");
        assert_eq!((text.as_str(), step.changes.len()), ("ab", 2));
        history.redo(&mut text).expect("redo");
        assert_eq!(text, "axb");
    }

    #[test]
    fn a_group_of_changes_undoes_together() {
        let (mut history, mut text) = (History::default(), String::from("abc"));
        for (at, removed) in [(0, "a"), (0, "b")] {
            text.replace_range(at..at + 1, "");
            history.extend_group(
                0,
                [Change {
                    at,
                    removed: removed.to_owned(),
                    inserted: String::new(),
                }],
            );
        }
        assert!(history.group_open());
        history.undo(&mut text).expect("the group");
        assert_eq!(text, "abc");
    }
}
