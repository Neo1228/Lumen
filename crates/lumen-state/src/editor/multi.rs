//! Multi-cursor editing for the plain editor: extra carets at the same column, Alt+click
//! carets, next-occurrence selection (Cmd+D) and edits applied at every cursor. One such edit is
//! one transaction of the buffer's history, so it undoes in one step with the carets back.

use std::ops::Range;

use lumen_core::textfield::boundary;
use lumen_editor::transaction::{Caret, Carets, Transaction};
use lumen_input::{Chord, ChordKey, KeyInput};

use super::CaretSpan;
use crate::State;
use crate::status::StatusMessage;

/// One caret and its optional selection anchor (byte offsets on character boundaries).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CursorSpan {
    pub caret: usize,
    pub anchor: Option<usize>,
}

impl CursorSpan {
    pub(super) fn range(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor.filter(|anchor| *anchor != self.caret)?;
        Some((anchor.min(self.caret), anchor.max(self.caret)))
    }

    fn start(&self) -> usize {
        self.range().map_or(self.caret, |(start, _)| start)
    }

    fn history_caret(self) -> Caret {
        Caret {
            cursor: self.caret,
            anchor: self.anchor,
        }
    }

    fn from_history(caret: Caret) -> Self {
        Self {
            caret: caret.cursor,
            anchor: caret.anchor,
        }
    }
}

fn carets(primary: CursorSpan, extras: &[CursorSpan]) -> Carets {
    Carets {
        primary: primary.history_caret(),
        extra: extras.iter().map(|span| span.history_caret()).collect(),
    }
}

/// A rectangular (column) selection: anchor and head as (line, character column).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BlockSelection {
    pub anchor: (usize, usize),
    pub head: (usize, usize),
}

impl BlockSelection {
    /// `((top_line, left_col), (bottom_line, right_col))`.
    pub(crate) fn normalized(self) -> ((usize, usize), (usize, usize)) {
        let (l1, c1) = self.anchor;
        let (l2, c2) = self.head;
        ((l1.min(l2), c1.min(c2)), (l1.max(l2), c1.max(c2)))
    }
}

/// Extra cursors of the open buffer and the column selection.
#[derive(Default)]
pub(crate) struct MultiState {
    pub(crate) cursors: Vec<CursorSpan>,
    /// Active column selection started with Alt+Shift drag.
    pub(crate) block: Option<BlockSelection>,
}

impl MultiState {
    pub(crate) fn clear(&mut self) {
        self.cursors.clear();
        self.block = None;
    }

    pub(crate) fn has_cursors(&self) -> bool {
        !self.cursors.is_empty()
    }
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn word_at(text: &str, caret: usize) -> Option<(usize, usize)> {
    let caret = boundary::floor(text, caret);
    let mut start = caret;
    let mut end = caret;
    if let Some(ch) = text[caret..].chars().next().filter(|ch| is_word_char(*ch)) {
        let _ = ch;
        while let Some(prev) = text[..start]
            .chars()
            .next_back()
            .filter(|ch| is_word_char(*ch))
        {
            start -= prev.len_utf8();
        }
        while let Some(next) = text[end..].chars().next().filter(|ch| is_word_char(*ch)) {
            end += next.len_utf8();
        }
    } else if let Some(prev) = text[..start]
        .chars()
        .next_back()
        .filter(|ch| is_word_char(*ch))
    {
        start -= prev.len_utf8();
        while let Some(prev) = text[..start]
            .chars()
            .next_back()
            .filter(|ch| is_word_char(*ch))
        {
            start -= prev.len_utf8();
        }
        while let Some(next) = text[end..].chars().next().filter(|ch| is_word_char(*ch)) {
            end += next.len_utf8();
        }
    }
    (start < end).then_some((start, end))
}

fn line_column(text: &str, offset: usize) -> (usize, usize) {
    let offset = boundary::floor(text, offset);
    let start = boundary::line_start(text, offset);
    (
        boundary::line_of(text, offset),
        text[start..offset].chars().count(),
    )
}

fn offset_at(text: &str, line: usize, column: usize) -> usize {
    let mut start = 0usize;
    for _ in 0..line {
        match text[start..].find('\n') {
            Some(at) => start += at + 1,
            None => return boundary::line_end(text, text.len()),
        }
    }
    let end = boundary::line_end(text, start);
    boundary::at_column(text, start, column).min(end)
}

fn sorted_unique(mut spans: Vec<CursorSpan>) -> Vec<CursorSpan> {
    spans.sort_by_key(|span| span.start());
    spans.dedup_by_key(|span| span.start());
    spans
}

impl State {
    fn primary_span(&self) -> Option<CursorSpan> {
        self.code.editor.as_ref().map(|editor| CursorSpan {
            caret: editor.cursor,
            anchor: editor.anchor,
        })
    }

    /// Number of edit cursors (the primary plus the extra ones).
    pub fn editor_cursor_count(&self) -> usize {
        1 + usize::from(self.code.editor.is_some()) * self.code.tools.multi.cursors.len()
    }

    /// All carets of the open buffer as (line, character column) pairs, for painting.
    pub(crate) fn editor_extra_carets(&self) -> Vec<CaretSpan> {
        let Some(editor) = self.code.editor.as_ref() else {
            return Vec::new();
        };
        let text = &editor.text;
        self.code
            .tools
            .multi
            .cursors
            .iter()
            .filter(|span| span.caret <= text.len())
            .map(|span| {
                let caret = line_column(text, span.caret);
                let selection = span.range().map(|(start, end)| {
                    let a = line_column(text, start);
                    let b = line_column(text, end);
                    if a <= b { (a, b) } else { (b, a) }
                });
                (caret, selection)
            })
            .collect()
    }

    /// Cmd+Alt+Up/Down: add a caret one line above or below the outermost caret, at its column.
    pub fn multi_add_cursor_vertical(&mut self, down: bool) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let text = &editor.text;
        let line_count =
            text.lines().count().max(1) + usize::from(text.ends_with('\n') || text.is_empty());
        let primary_line = boundary::line_of(text, editor.cursor);
        let lines: Vec<usize> = std::iter::once(primary_line)
            .chain(
                self.code
                    .tools
                    .multi
                    .cursors
                    .iter()
                    .map(|span| boundary::line_of(text, span.caret)),
            )
            .collect();
        let target = if down {
            lines.iter().copied().max().unwrap_or(0) + 1
        } else {
            let top = lines.iter().copied().min().unwrap_or(0);
            if top == 0 {
                return;
            }
            top - 1
        };
        if target >= line_count {
            return;
        }
        let (_, column) = line_column(text, editor.cursor);
        let offset = offset_at(text, target, column);
        if offset == editor.cursor
            || self
                .code
                .tools
                .multi
                .cursors
                .iter()
                .any(|span| span.caret == offset)
        {
            return;
        }
        self.code.tools.multi.cursors.push(CursorSpan {
            caret: offset,
            anchor: None,
        });
        self.code.tools.multi.cursors =
            sorted_unique(std::mem::take(&mut self.code.tools.multi.cursors));
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "a11y_i18n.plural.state.msg.arg0_cursors",
            &[(
                "arg0",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(self.editor_cursor_count()))),
            )],
        ));
        self.mark_dirty();
    }

    /// Alt+click: add a caret at `offset` (without removing the existing ones).
    pub fn multi_add_cursor_at(&mut self, offset: usize) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let offset = boundary::floor(&editor.text, offset);
        if offset != editor.cursor
            && !self
                .code
                .tools
                .multi
                .cursors
                .iter()
                .any(|span| span.caret == offset)
        {
            self.code.tools.multi.cursors.push(CursorSpan {
                caret: offset,
                anchor: None,
            });
            self.code.tools.multi.cursors =
                sorted_unique(std::mem::take(&mut self.code.tools.multi.cursors));
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "a11y_i18n.plural.state.msg.arg0_cursors",
                &[(
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(self.editor_cursor_count()))),
                )],
            ));
        }
        self.mark_dirty();
    }

    /// Drop every extra cursor (Escape), leaving the primary selection intact.
    pub fn clear_multi_cursors(&mut self) -> bool {
        if self.code.tools.multi.cursors.is_empty() {
            return false;
        }
        self.code.tools.multi.cursors.clear();
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.single_cursor"));
        self.mark_dirty();
        true
    }

    /// Normalized column selection `((top_line, left_col), (bottom_line, right_col))`.
    pub fn editor_block_selection(&self) -> Option<((usize, usize), (usize, usize))> {
        self.code.editor.as_ref()?;
        self.code.tools.multi.block.map(BlockSelection::normalized)
    }

    /// Start a column selection at the byte `offset` (Alt+Shift press): one corner is fixed and
    /// the head follows the pointer until release.
    pub fn multi_start_box_selection(&mut self, offset: usize) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let position = line_column(&editor.text, offset);
        self.code.tools.multi.cursors.clear();
        self.code.tools.multi.block = Some(BlockSelection {
            anchor: position,
            head: position,
        });
        self.edit_buffer(|field| field.move_to(offset, false));
        self.mark_dirty();
    }

    /// Extend the column selection to the byte `offset`. True when the head moved.
    pub fn multi_extend_box_selection(&mut self, offset: usize) -> bool {
        let Some(editor) = self.code.editor.as_ref() else {
            return false;
        };
        let Some(block) = self.code.tools.multi.block else {
            return false;
        };
        let head = line_column(&editor.text, offset);
        if block.head == head {
            return false;
        }
        if let Some(block) = self.code.tools.multi.block.as_mut() {
            block.head = head;
        }
        self.mark_dirty();
        true
    }

    /// Drop the column selection without editing. True when one was active.
    pub fn clear_box_selection(&mut self) -> bool {
        if self.code.tools.multi.block.take().is_some() {
            self.mark_dirty();
            true
        } else {
            false
        }
    }

    /// Replace the rectangular selection on every covered line with `insert` as one undo step.
    fn block_replace(&mut self, insert: &str) {
        let Some(((first_line, left), (last_line, right))) = self.editor_block_selection() else {
            return;
        };
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let text = editor.text.clone();
        let mut line_start = 0usize;
        for _ in 0..first_line {
            line_start = match text[line_start..].find('\n') {
                Some(at) => line_start + at + 1,
                None => text.len(),
            };
        }
        let mut edits: Vec<(usize, usize, String)> = Vec::new();
        let mut cursor = line_start;
        for line in first_line..=last_line {
            let line_end = boundary::line_end(&text, cursor);
            let line_len = text[cursor..line_end].chars().count();
            let from_col = left.min(line_len);
            let to_col = right.min(line_len).max(from_col);
            let start = boundary::at_column(&text, cursor, from_col).min(line_end);
            let end = boundary::at_column(&text, cursor, to_col).min(line_end);
            edits.push((start, end, insert.to_owned()));
            if line < last_line {
                cursor = match text[line_end..].find('\n') {
                    Some(at) => line_end + at + 1,
                    None => text.len(),
                };
            }
        }
        if edits.is_empty() {
            self.code.tools.multi.block = None;
            return;
        }
        let first_caret = edits[0].0 + insert.len();
        self.code.tools.multi.block = None;
        let primary = CursorSpan {
            caret: first_caret,
            anchor: None,
        };
        let edits = edits
            .into_iter()
            .map(|(start, end, replacement)| (start..end, replacement))
            .collect();
        self.multi_commit(edits, primary, Vec::new());
    }

    /// Keys while a column selection is active: typing replaces the rectangle, Backspace and
    /// Delete clear it, Escape drops it, and other keys dismiss it and continue normally.
    pub(super) fn block_editor_key(&mut self, key: &KeyInput) -> bool {
        if self.code.tools.multi.block.is_none() {
            return false;
        }
        match key {
            KeyInput::Escape => {
                self.clear_box_selection();
                self.status =
                    StatusMessage::info(crate::i18n::tr("state.msg.column_selection_cleared"));
                true
            }
            KeyInput::Text(text) => {
                let clean: String = text.chars().filter(|c| !c.is_control()).collect();
                if clean.is_empty() {
                    return true;
                }
                self.note_edit_time();
                self.block_replace(&clean);
                self.lsp_after_typing(clean.chars().next_back());
                true
            }
            KeyInput::Enter | KeyInput::Newline => {
                self.note_edit_time();
                self.block_replace("\n");
                true
            }
            KeyInput::Tab => {
                let unit = self.code.tools.indent.unit();
                self.note_edit_time();
                self.block_replace(&unit);
                true
            }
            KeyInput::Backspace | KeyInput::Delete => {
                self.note_edit_time();
                self.block_replace("");
                true
            }
            KeyInput::Preedit(_) => true,
            _ => {
                self.clear_box_selection();
                false
            }
        }
    }

    /// Cmd+D: select the word under the caret, then add the next occurrence as an extra cursor
    /// selection on each press.
    pub fn multi_select_next_occurrence(&mut self) {
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let text = editor.text.clone();
        let Some(primary) = self.primary_span() else {
            return;
        };
        let selected = primary
            .range()
            .map(|(start, end)| (text[start..end].to_owned(), start, end));
        let (needle, first_start, first_end) = match selected {
            Some((needle, start, end)) if !needle.is_empty() && !needle.contains('\n') => {
                (needle, start, end)
            }
            _ => match word_at(&text, primary.caret) {
                Some((start, end)) => (text[start..end].to_owned(), start, end),
                None => {
                    self.status = StatusMessage::info(crate::i18n::tr(
                        "state.msg.nothing_to_select_at_the_caret",
                    ));
                    return;
                }
            },
        };
        // First press with no selection and no extra cursors: just select the word.
        if primary.range().is_none() && self.code.tools.multi.cursors.is_empty() {
            self.edit_buffer(|field| field.select(first_start..first_end));
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.selected_needle_press_again_for_next",
                &[(
                    "needle",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&needle)),
                )],
            ));
            return;
        }
        // Already-selected ranges (primary plus extras) decide what counts as the next match.
        let mut taken: Vec<(usize, usize)> = primary.range().into_iter().collect();
        taken.extend(
            self.code
                .tools
                .multi
                .cursors
                .iter()
                .filter_map(CursorSpan::range),
        );
        let after = taken.iter().map(|(_, end)| *end).max().unwrap_or(first_end);
        let overlaps = |start: usize, end: usize| taken.iter().any(|(a, b)| start < *b && *a < end);
        let mut found = None;
        let mut from = after;
        while let Some(rel) = text[from..].find(&needle) {
            let start = from + rel;
            let end = start + needle.len();
            if !overlaps(start, end) {
                found = Some((start, end));
                break;
            }
            from = start + needle.len().max(1);
            if from >= text.len() {
                break;
            }
        }
        if found.is_none() {
            // Wrap around to the start once.
            from = 0;
            while from < first_start {
                let Some(rel) = text[from..first_start.min(text.len())].find(&needle) else {
                    break;
                };
                let start = from + rel;
                let end = start + needle.len();
                if !overlaps(start, end) {
                    found = Some((start, end));
                    break;
                }
                from = start + needle.len().max(1);
            }
        }
        let Some((start, end)) = found else {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.no_more_matches_for_needle",
                &[(
                    "needle",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&needle)),
                )],
            ));
            return;
        };
        // Make sure the primary holds the first selection so the primary range covers a match.
        if primary.range().is_none()
            && let Some(editor) = self.code.editor.as_mut()
        {
            editor.anchor = Some(first_start);
            editor.cursor = first_end;
            self.code.tools.field = lumen_core::textfield::TextField::default();
        }
        self.code.tools.multi.cursors.push(CursorSpan {
            caret: end,
            anchor: Some(start),
        });
        self.code.tools.multi.cursors =
            sorted_unique(std::mem::take(&mut self.code.tools.multi.cursors));
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "a11y_i18n.plural.state.msg.arg0_cursors_arg1_selected",
            &[
                (
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(self.editor_cursor_count()))),
                ),
                (
                    "arg1",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&needle)),
                ),
            ],
        ));
        self.mark_dirty();
    }

    /// Put the carets where `primary` and `extras` say and bring the view up to date.
    fn multi_place(&mut self, primary: CursorSpan, extras: Vec<CursorSpan>, text_changed: bool) {
        let Some(editor) = self.code.editor.as_mut() else {
            return;
        };
        editor.cursor = boundary::floor(&editor.text, primary.caret);
        editor.anchor = primary
            .anchor
            .filter(|anchor| *anchor != editor.cursor && *anchor <= editor.text.len());
        editor.dirty = editor.text != editor.original_text;
        let (cursor, anchor) = (editor.cursor, editor.anchor);
        self.code.tools.multi.cursors = sorted_unique(extras);
        // The shared field remembers a selection of its own; bring it to the same place.
        let mut field = std::mem::take(&mut self.code.tools.field);
        field.swap_in(std::mem::take(&mut editor.text), cursor);
        field.move_to(anchor.unwrap_or(cursor), false);
        field.move_to(cursor, anchor.is_some());
        editor.text = field.swap_out().0;
        self.code.tools.field = field;
        if text_changed && editor.dirty {
            self.promote_preview_active();
        }
        self.sync_editor_view(text_changed);
        self.ensure_editor_caret_visible();
        self.split_follow_caret();
    }

    /// Make the replacements of one edit at every cursor as a single history step.
    pub(super) fn multi_commit(
        &mut self,
        edits: Vec<(Range<usize>, String)>,
        new_primary: CursorSpan,
        new_extras: Vec<CursorSpan>,
    ) {
        let Some(primary) = self.primary_span() else {
            return;
        };
        let before = carets(primary, &self.code.tools.multi.cursors);
        let after = carets(new_primary, &new_extras);
        let Some(editor) = self.code.editor.as_mut() else {
            return;
        };
        let step = Transaction::replace_ranges(&mut editor.text, edits, before, after);
        let changed = step.is_some();
        if let Some(step) = step {
            editor.history.record(step);
        }
        self.multi_place(new_primary, new_extras, changed);
        if changed {
            self.lsp_after_typing(None);
        }
    }

    /// Cmd+Z / Cmd+Shift+Z of the plain editor: one step of the buffer's history, with the
    /// carets it had. `false` with nothing left to undo or redo.
    pub(super) fn plain_undo_redo(&mut self, redo: bool) -> bool {
        let Some(editor) = self.code.editor.as_mut() else {
            return false;
        };
        let step = if redo { editor.redo() } else { editor.undo() };
        let Some(step) = step else {
            return false;
        };
        let carets = if redo { step.after } else { step.before };
        let several = step.changes.len() > 1 || !carets.extra.is_empty();
        let extras = carets
            .extra
            .into_iter()
            .map(CursorSpan::from_history)
            .collect();
        self.multi_place(CursorSpan::from_history(carets.primary), extras, true);
        if several {
            self.status = StatusMessage::info(if redo {
                crate::i18n::tr("state.msg.redo")
            } else {
                crate::i18n::tr("inspector.search.undo")
            });
        }
        true
    }

    fn all_spans(&self) -> Option<(Vec<CursorSpan>, CursorSpan)> {
        let primary = self.primary_span()?;
        if self.code.tools.multi.cursors.is_empty() {
            return None;
        }
        Some((self.code.tools.multi.cursors.clone(), primary))
    }

    /// Insert `insert` at every cursor, replacing each selection. A single typed character
    /// auto-closes pairs, wraps selections and steps over closers like the single-caret editor.
    pub(super) fn multi_insert_text(&mut self, insert: &str) {
        let Some((extras, primary)) = self.all_spans() else {
            return;
        };
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let text = editor.text.clone();
        let mut chars = insert.chars();
        let single = match (chars.next(), chars.next()) {
            (Some(ch), None) => Some(ch),
            _ => None,
        };
        let language = self.editor_language();
        self.apply_replacements(&text, &extras, primary, |span, text| {
            let (start, end) = span.range().unwrap_or((span.caret, span.caret));
            let Some(ch) = single else {
                return Some((start, end, insert.to_owned(), insert.len()));
            };
            if span.range().is_some() {
                if let Some(closer) = lumen_editor::indent::pair_for(ch) {
                    let selected = &text[start..end];
                    let wrapped = format!("{ch}{selected}{closer}");
                    let inner_end = ch.len_utf8() + selected.len();
                    return Some((start, end, wrapped, inner_end));
                }
                return Some((start, end, insert.to_owned(), insert.len()));
            }
            let caret = span.caret.min(text.len());
            let prev = text[..caret].chars().next_back();
            let next = text[caret..].chars().next();
            if lumen_editor::indent::skips_over(ch, next) {
                return Some((caret, caret, String::new(), ch.len_utf8()));
            }
            if let Some(closer) = lumen_editor::indent::pair_for(ch)
                && lumen_editor::indent::should_auto_close(ch, prev, next, language)
            {
                return Some((caret, caret, format!("{ch}{closer}"), ch.len_utf8()));
            }
            Some((start, end, insert.to_owned(), insert.len()))
        });
    }

    /// Enter at every cursor: newline plus the current line's leading indentation.
    pub(super) fn multi_newline(&mut self) {
        let Some((extras, primary)) = self.all_spans() else {
            return;
        };
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let text = editor.text.clone();
        self.apply_replacements(&text, &extras, primary, |span, text| {
            let (start, end) = span.range().unwrap_or((span.caret, span.caret));
            let line_start = boundary::line_start(text, start);
            let indent: String = text[line_start..start]
                .chars()
                .take_while(|ch| *ch == ' ' || *ch == '\t')
                .collect();
            let indent = if start > line_start + indent.len() {
                indent
            } else {
                String::new()
            };
            let insert = format!("\n{indent}");
            let len = insert.len();
            Some((start, end, insert, len))
        });
    }

    /// Backspace at every cursor: delete the selection, an empty pair around the caret, or the
    /// character before each caret.
    pub(super) fn multi_backspace(&mut self) {
        let Some((extras, primary)) = self.all_spans() else {
            return;
        };
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let text = editor.text.clone();
        self.apply_replacements(&text, &extras, primary, |span, text| {
            let (start, end) = match span.range() {
                Some(range) => range,
                None => {
                    let prev = boundary::prev(text, span.caret);
                    let prev_ch = text[..span.caret].chars().next_back();
                    let next_ch = text[span.caret..].chars().next();
                    if lumen_editor::indent::deletes_pair_backspace(prev_ch, next_ch) {
                        let end = boundary::next(text, span.caret);
                        (prev, end)
                    } else {
                        (prev, span.caret)
                    }
                }
            };
            (start < end || span.range().is_some()).then_some((start, end, String::new(), 0))
        });
    }

    /// Delete at every cursor: delete the selection, or the character after each caret.
    pub(super) fn multi_delete(&mut self) {
        let Some((extras, primary)) = self.all_spans() else {
            return;
        };
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let text = editor.text.clone();
        self.apply_replacements(&text, &extras, primary, |span, text| {
            let (start, end) = match span.range() {
                Some(range) => range,
                None => {
                    let next = boundary::next(text, span.caret);
                    (span.caret, next)
                }
            };
            (start < end || span.range().is_some()).then_some((start, end, String::new(), 0))
        });
    }

    /// Apply a replacement per cursor and commit the result as one undo step. The closure returns
    /// `(start, end, insert, caret offset inside insert)`.
    fn apply_replacements(
        &mut self,
        text: &str,
        extras: &[CursorSpan],
        primary: CursorSpan,
        build: impl Fn(CursorSpan, &str) -> Option<(usize, usize, String, usize)>,
    ) {
        // Cursor 0 is the primary, 1.. are the extras.
        let mut spans: Vec<CursorSpan> = Vec::with_capacity(extras.len() + 1);
        spans.push(primary);
        spans.extend_from_slice(extras);
        let mut edits: Vec<(usize, usize, String, usize, usize)> = Vec::new();
        for (index, span) in spans.iter().enumerate() {
            if let Some((start, end, insert, caret)) = build(*span, text) {
                let start = boundary::floor(text, start).min(text.len());
                let end = boundary::floor(text, end).min(text.len()).max(start);
                edits.push((start, end, insert, caret, index));
            }
        }
        // Drop overlapping edits (they share a character); the primary wins over an extra.
        edits.sort_by_key(|(start, end, _, _, index)| (*start, *end, *index));
        let mut kept: Vec<(usize, usize, String, usize, usize)> = Vec::new();
        let mut last_end = 0usize;
        for edit in edits {
            if edit.0 < last_end && edit.1 > edit.0 {
                continue;
            }
            if edit.0 == edit.1 && edit.0 < last_end {
                continue;
            }
            last_end = edit.1.max(last_end);
            kept.push(edit);
        }
        if kept.is_empty() {
            return;
        }
        // New offsets: walk edits in ascending order accumulating the byte delta.
        let mut delta: isize = 0;
        let mut new_positions: Vec<(usize, usize)> = vec![(primary.caret, 0); spans.len()];
        for (start, end, insert, caret, index) in &kept {
            let new_start = (*start as isize + delta) as usize;
            let new_caret = new_start + *caret;
            new_positions[*index] = (new_caret, new_start);
            delta += insert.len() as isize - (*end - *start) as isize;
        }
        // Cursors whose span had no edit move by the delta of edits before them.
        let mut movement: Vec<(usize, isize)> = kept
            .iter()
            .map(|(start, end, insert, _, _)| {
                (*start, insert.len() as isize - (*end - *start) as isize)
            })
            .collect();
        movement.sort_by_key(|(start, _)| *start);
        let shift = |offset: usize| -> usize {
            let mut delta = 0isize;
            for (start, change) in &movement {
                if *start > offset {
                    break;
                }
                delta += change;
            }
            (offset as isize + delta).max(0) as usize
        };
        let edited: Vec<usize> = kept.iter().map(|(_, _, _, _, index)| *index).collect();
        let position = |index: usize, span: &CursorSpan| -> usize {
            if edited.contains(&index) {
                new_positions[index].0
            } else {
                shift(span.caret)
            }
        };
        let new_primary = CursorSpan {
            caret: position(0, &primary),
            anchor: None,
        };
        let new_extras: Vec<CursorSpan> = spans
            .iter()
            .enumerate()
            .skip(1)
            .map(|(index, span)| CursorSpan {
                caret: position(index, span),
                anchor: None,
            })
            .collect();
        let edits = kept
            .into_iter()
            .map(|(start, end, insert, _, _)| (start..end, insert))
            .collect();
        self.multi_commit(edits, new_primary, new_extras);
    }

    /// Move every cursor for a plain arrow/home/end/page key.
    pub(super) fn multi_move(&mut self, key: &KeyInput) -> bool {
        let Some((extras, primary)) = self.all_spans() else {
            return false;
        };
        let Some(editor) = self.code.editor.as_ref() else {
            return false;
        };
        let text = editor.text.clone();
        let move_one = |span: CursorSpan, key: &KeyInput| -> CursorSpan {
            let (line, column) = line_column(&text, span.caret);
            let caret = match key {
                KeyInput::Left => boundary::prev(&text, span.caret),
                KeyInput::Right => boundary::next(&text, span.caret),
                KeyInput::Up => {
                    if line == 0 {
                        boundary::line_start(&text, span.caret)
                    } else {
                        offset_at(&text, line - 1, column)
                    }
                }
                KeyInput::Down => {
                    let last = text.lines().count().max(1);
                    let line_count = last + usize::from(text.ends_with('\n') || text.is_empty());
                    if line + 1 >= line_count {
                        boundary::line_end(&text, span.caret)
                    } else {
                        offset_at(&text, line + 1, column)
                    }
                }
                KeyInput::Home => boundary::line_start(&text, span.caret),
                KeyInput::End => boundary::line_end(&text, span.caret),
                KeyInput::PageUp | KeyInput::PageDown => {
                    let step = 20usize;
                    let target = if matches!(key, KeyInput::PageUp) {
                        line.saturating_sub(step)
                    } else {
                        line.saturating_add(step)
                    };
                    offset_at(&text, target, column)
                }
                _ => return span,
            };
            CursorSpan {
                caret,
                anchor: None,
            }
        };
        let new_primary = move_one(primary, key);
        let new_extras: Vec<CursorSpan> =
            extras.into_iter().map(|span| move_one(span, key)).collect();
        if let Some(editor) = self.code.editor.as_mut() {
            editor.history.break_run();
        }
        self.multi_place(new_primary, new_extras, false);
        true
    }

    /// Modifier chords the plain editor owns before the global keymap: Cmd+Alt+Up/Down adds
    /// carets vertically (the chat navigation chords use the same keys outside the editor).
    pub(crate) fn multi_editor_chord(&mut self, chord: Chord) -> bool {
        if chord.mods.cmd
            && chord.mods.alt
            && !chord.mods.shift
            && matches!(chord.key, ChordKey::Up | ChordKey::Down)
        {
            self.multi_add_cursor_vertical(chord.key == ChordKey::Down);
            return true;
        }
        false
    }

    /// Plain editor keys while extra cursors are active. Returns true when handled.
    pub(super) fn multi_editor_key(&mut self, key: &KeyInput) -> bool {
        if !self.code.tools.multi.has_cursors() {
            return false;
        }
        match key {
            KeyInput::Escape => {
                self.clear_multi_cursors();
                true
            }
            KeyInput::Text(text) => {
                self.note_edit_time();
                self.multi_insert_text(text);
                true
            }
            KeyInput::Preedit(_) => true,
            KeyInput::Backspace => {
                self.note_edit_time();
                self.multi_backspace();
                true
            }
            KeyInput::Delete => {
                self.note_edit_time();
                self.multi_delete();
                true
            }
            KeyInput::Enter | KeyInput::Newline => {
                self.note_edit_time();
                self.multi_newline();
                true
            }
            KeyInput::Tab => {
                let unit = self.code.tools.indent.unit();
                self.note_edit_time();
                self.multi_insert_text(&unit);
                true
            }
            KeyInput::BackTab => {
                let unit = self.code.tools.indent.unit();
                let _ = unit;
                true
            }
            KeyInput::Left
            | KeyInput::Right
            | KeyInput::Up
            | KeyInput::Down
            | KeyInput::Home
            | KeyInput::End
            | KeyInput::PageUp
            | KeyInput::PageDown => self.multi_move(key),
            _ => false,
        }
    }
}
