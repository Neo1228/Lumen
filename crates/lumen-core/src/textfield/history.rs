//! Undo/redo as a list of text replacements with typing/deleting coalescing.

use std::collections::VecDeque;
use std::ops::Range;

/// Maximum number of undo steps kept.
pub(super) const HISTORY_CAP: usize = 200;

/// Most text bytes the undo stack keeps (removed + inserted runs). A whole-buffer replacement
/// (format on save, reload) stores the file twice, so a step count alone would let 200 of them
/// hold hundreds of megabytes. The newest step always stays undoable.
pub(super) const HISTORY_MAX_BYTES: usize = 8 * 1024 * 1024;

/// What produced an edit; consecutive edits of one kind merge into a single undo step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EditKind {
    /// Typed a single grapheme; merges while the class (space / non-space) stays the same.
    Type { space: bool },
    /// Backspace over one grapheme.
    DeleteBack,
    /// Forward delete over one grapheme.
    DeleteForward,
    /// Anything else (paste, cut, delete word/line, replace selection, formatter): never merges.
    Other,
}

/// One replacement: `removed` was at `at..at + inserted.len()` after the edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Edit {
    pub(super) at: usize,
    pub(super) removed: String,
    pub(super) inserted: String,
    pub(super) caret_before: usize,
    pub(super) anchor_before: Option<usize>,
    pub(super) caret_after: usize,
    kind: EditKind,
}

impl Edit {
    pub(super) fn new(
        at: usize,
        removed: String,
        inserted: String,
        before: (usize, Option<usize>),
        caret_after: usize,
        kind: EditKind,
    ) -> Self {
        Self {
            at,
            removed,
            inserted,
            caret_before: before.0,
            anchor_before: before.1,
            caret_after,
            kind,
        }
    }

    fn bytes(&self) -> usize {
        self.removed.len() + self.inserted.len()
    }

    fn range_after(&self) -> Range<usize> {
        self.at..self.at + self.inserted.len()
    }
}

/// Undo and redo stacks. Pure data: no clock, the owner calls [`History::break_group`] on caret
/// moves so that typing after a move starts a new step.
#[derive(Clone, Debug, Default)]
pub(super) struct History {
    undo: VecDeque<Edit>,
    redo: Vec<Edit>,
    open: bool,
}

impl History {
    pub(super) fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.open = false;
    }

    pub(super) fn break_group(&mut self) {
        self.open = false;
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub(super) fn record(&mut self, edit: Edit) {
        self.redo.clear();
        if self.open
            && let Some(last) = self.undo.back_mut()
            && merge(last, &edit)
        {
            return;
        }
        self.push_undo(edit);
        self.open = !matches!(
            self.undo.back().map(|e| e.kind),
            Some(EditKind::Other) | None
        );
    }

    pub(super) fn pop_undo(&mut self) -> Option<Edit> {
        self.open = false;
        self.undo.pop_back()
    }

    pub(super) fn pop_redo(&mut self) -> Option<Edit> {
        self.open = false;
        self.redo.pop()
    }

    pub(super) fn push_redo(&mut self, edit: Edit) {
        self.redo.push(edit);
    }

    pub(super) fn push_undo(&mut self, edit: Edit) {
        self.undo.push_back(edit);
        let mut bytes: usize = self.undo.iter().map(Edit::bytes).sum();
        while self.undo.len() > HISTORY_CAP || (self.undo.len() > 1 && bytes > HISTORY_MAX_BYTES) {
            if let Some(oldest) = self.undo.pop_front() {
                bytes -= oldest.bytes();
            }
        }
    }
}

/// Merge `next` into `last` when they are one continuous typing or deleting run.
fn merge(last: &mut Edit, next: &Edit) -> bool {
    match (last.kind, next.kind) {
        (EditKind::Type { space: a }, EditKind::Type { space: b })
            if a == b
                && last.removed.is_empty()
                && next.removed.is_empty()
                && next.at == last.range_after().end =>
        {
            last.inserted.push_str(&next.inserted);
            last.caret_after = next.caret_after;
            true
        }
        (EditKind::DeleteBack, EditKind::DeleteBack)
            if last.inserted.is_empty()
                && next.inserted.is_empty()
                && next.at + next.removed.len() == last.at =>
        {
            last.removed.insert_str(0, &next.removed);
            last.at = next.at;
            last.caret_after = next.caret_after;
            true
        }
        (EditKind::DeleteForward, EditKind::DeleteForward)
            if last.inserted.is_empty() && next.inserted.is_empty() && next.at == last.at =>
        {
            last.removed.push_str(&next.removed);
            last.caret_after = next.caret_after;
            true
        }
        _ => false,
    }
}

/// True when `edit` still describes the text: the inserted run is where it says it is.
pub(super) fn applies_undo(text: &str, edit: &Edit) -> bool {
    let range = edit.range_after();
    text.get(range).is_some_and(|slice| slice == edit.inserted)
}

/// True when the removed run is where redo expects to find it.
pub(super) fn applies_redo(text: &str, edit: &Edit) -> bool {
    let end = edit.at + edit.removed.len();
    text.get(edit.at..end)
        .is_some_and(|slice| slice == edit.removed)
}
