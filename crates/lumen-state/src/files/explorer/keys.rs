//! Keyboard navigation, type-ahead and inline/filter key editing of the file explorer.

use std::time::Instant;

use lumen_input::{Chord, ChordKey, KeyInput};

use super::model::{InlineEdit, TYPEAHEAD_WINDOW, edit_field};
use super::view::SelectMode;
use crate::State;
use crate::status::StatusMessage;
use crate::types::FocusArea;

impl State {
    // ---- keyboard ---------------------------------------------------------------------------

    pub fn files_text_input_active(&self) -> bool {
        self.focus() == FocusArea::Files
            && (self.files.tree.explorer.inline.is_some()
                || self
                    .files
                    .tree
                    .explorer
                    .filter
                    .as_ref()
                    .is_some_and(|filter| filter.focused))
    }

    /// Keys with Alt/Shift/Cmd held while the file explorer has focus.
    pub(crate) fn files_chord(&mut self, chord: Chord) -> bool {
        if self.focus() != FocusArea::Files || !self.layout.inspector_open {
            return false;
        }
        if let Some(inline) = self.files.tree.explorer.inline.as_mut() {
            return inline_chord(inline, chord);
        }
        if self
            .files
            .tree
            .explorer
            .filter
            .as_ref()
            .is_some_and(|filter| filter.focused)
        {
            if chord.mods.cmd && chord.key == ChordKey::Char('a') {
                if let Some(filter) = self.files.tree.explorer.filter.as_mut() {
                    filter.field.select_all();
                }
                return true;
            }
            return false;
        }
        let mods = chord.mods;
        match chord.key {
            ChordKey::F(2) if !mods.cmd && !mods.alt && !mods.shift => {
                if let Some(path) = self.files.tree.explorer.cursor.clone() {
                    self.start_inline_rename(&path);
                    return true;
                }
                false
            }
            // Undo, Redo, Delete, Copy path and Toggle dotfiles are keymap rows (Explorer scope).
            ChordKey::Char('f') if mods.cmd && !mods.shift && !mods.alt => {
                self.open_file_filter();
                true
            }
            ChordKey::Char('a') if mods.cmd && !mods.shift && !mods.alt => {
                self.file_select_all();
                true
            }
            ChordKey::Down | ChordKey::Up if mods.shift && !mods.cmd && !mods.alt => {
                let step: i32 = if chord.key == ChordKey::Down { 1 } else { -1 };
                self.file_move_cursor(step, true);
                true
            }
            _ => false,
        }
    }

    /// Plain keys while the file explorer has focus. True when consumed.
    pub(crate) fn files_key(&mut self, key: &KeyInput) -> bool {
        if self.focus() != FocusArea::Files
            || !self.layout.inspector_open
            || self.preview.viewer.is_some()
        {
            return false;
        }
        if self.files.tree.explorer.inline.is_some() {
            return self.inline_key(key);
        }
        if self
            .files
            .tree
            .explorer
            .filter
            .as_ref()
            .is_some_and(|filter| filter.focused)
        {
            return self.filter_key(key);
        }
        match key {
            KeyInput::Up => self.file_move_cursor(-1, false),
            KeyInput::Down => self.file_move_cursor(1, false),
            KeyInput::Left => self.file_key_left(),
            KeyInput::Right => self.file_key_right(),
            KeyInput::Home => self.file_jump_cursor(false),
            KeyInput::End => self.file_jump_cursor(true),
            KeyInput::PageUp => self.file_page_cursor(false),
            KeyInput::PageDown => self.file_page_cursor(true),
            KeyInput::Enter => {
                if let Some(path) = self.files.tree.explorer.cursor.clone() {
                    self.start_inline_rename(&path);
                    true
                } else {
                    false
                }
            }
            KeyInput::Delete => {
                let paths = self.menu_selection_or_cursor();
                self.delete_file_paths(&paths);
                true
            }
            KeyInput::Escape if self.file_filter_open() => {
                self.clear_file_filter();
                true
            }
            KeyInput::Text(text) if text == " " => {
                let Some(path) = self.files.tree.explorer.cursor.clone() else {
                    return false;
                };
                let is_dir = self
                    .file_rows()
                    .iter()
                    .find(|row| row.path == path)
                    .is_some_and(|row| row.is_dir);
                self.file_row_pressed(&path, is_dir);
                true
            }
            KeyInput::Text(text) => self.file_typeahead(text),
            _ => false,
        }
    }

    fn filter_key(&mut self, key: &KeyInput) -> bool {
        match key {
            KeyInput::Enter => {
                if let Some(filter) = self.files.tree.explorer.filter.as_mut() {
                    filter.focused = false;
                }
                true
            }
            KeyInput::Escape => {
                self.clear_file_filter();
                self.status = StatusMessage::info(crate::i18n::tr("state.msg.filter_cleared"));
                true
            }
            KeyInput::Down => {
                if let Some(filter) = self.files.tree.explorer.filter.as_mut() {
                    filter.focused = false;
                }
                self.file_move_cursor(1, false);
                true
            }
            KeyInput::Up => {
                if let Some(filter) = self.files.tree.explorer.filter.as_mut() {
                    filter.focused = false;
                }
                self.file_move_cursor(-1, false);
                true
            }
            other => {
                let changed = self
                    .files
                    .tree
                    .explorer
                    .filter
                    .as_mut()
                    .is_some_and(|filter| edit_field(&mut filter.field, other));
                if changed {
                    self.bump_file_tree();
                    self.files.tree.explorer.cursor = None;
                    self.file_rows_changed();
                }
                changed
            }
        }
    }

    fn inline_key(&mut self, key: &KeyInput) -> bool {
        match key {
            KeyInput::Enter => {
                self.commit_inline();
                true
            }
            KeyInput::Escape => {
                self.cancel_inline();
                true
            }
            other => {
                let changed = self
                    .files
                    .tree
                    .explorer
                    .inline
                    .as_mut()
                    .is_some_and(|inline| edit_field(&mut inline.field, other));
                changed
                    || matches!(
                        other,
                        KeyInput::Backspace | KeyInput::Delete | KeyInput::Left | KeyInput::Right
                    )
            }
        }
    }

    fn file_typeahead(&mut self, text: &str) -> bool {
        let now = Instant::now();
        let (buffer, at) = &mut self.files.tree.explorer.typeahead;
        let fresh = at.is_some_and(|at| now.duration_since(at) <= TYPEAHEAD_WINDOW);
        if !fresh {
            buffer.clear();
        }
        buffer.push_str(&text.to_lowercase());
        *at = Some(now);
        let needle = buffer.clone();
        let rows = self.file_rows();
        if rows.is_empty() {
            return false;
        }
        let start = self
            .files
            .tree
            .explorer
            .cursor
            .as_deref()
            .and_then(|cursor| rows.iter().position(|row| row.path == cursor))
            .unwrap_or(0);
        let count = rows.len();
        let hit = (1..=count)
            .map(|offset| (start + offset) % count)
            .find(|index| rows[*index].name.to_lowercase().starts_with(&needle))
            .or_else(|| {
                rows.iter()
                    .position(|row| row.name.to_lowercase().starts_with(&needle))
            });
        if let Some(index) = hit {
            let path = rows[index].path.clone();
            self.file_select(&path, SelectMode::Single);
            self.scroll_file_cursor_into_view(index);
        }
        !needle.is_empty()
    }

    fn file_move_cursor(&mut self, step: i32, extend: bool) -> bool {
        let rows = self.file_rows();
        if rows.is_empty() {
            return false;
        }
        let current = self
            .files
            .tree
            .explorer
            .cursor
            .as_deref()
            .and_then(|cursor| rows.iter().position(|row| row.path == cursor));
        let next = match current {
            Some(index) => {
                let raw = index as i32 + step;
                raw.clamp(0, rows.len() as i32 - 1) as usize
            }
            None => {
                if step < 0 {
                    rows.len() - 1
                } else {
                    0
                }
            }
        };
        let path = rows[next].path.clone();
        if extend {
            if self.files.tree.explorer.anchor.is_none() {
                self.files.tree.explorer.anchor = self
                    .files
                    .tree
                    .explorer
                    .cursor
                    .clone()
                    .or(Some(path.clone()));
            }
            self.files.tree.explorer.selected =
                range_paths(&rows, self.files.tree.explorer.anchor.as_deref(), &path);
            self.files.tree.explorer.cursor = Some(path);
        } else {
            self.file_select(&path, SelectMode::Single);
        }
        self.scroll_file_cursor_into_view(next);
        true
    }

    fn file_page_cursor(&mut self, forward: bool) -> bool {
        let page = 10;
        self.file_move_cursor(if forward { page } else { -page }, false)
    }

    fn file_jump_cursor(&mut self, end: bool) -> bool {
        let rows = self.file_rows();
        let Some(index) = (if end {
            rows.len().checked_sub(1)
        } else {
            (!rows.is_empty()).then_some(0)
        }) else {
            return false;
        };
        let path = rows[index].path.clone();
        self.file_select(&path, SelectMode::Single);
        self.scroll_file_cursor_into_view(index);
        true
    }

    fn file_key_right(&mut self) -> bool {
        let rows = self.file_rows();
        let Some(cursor) = self.files.tree.explorer.cursor.clone() else {
            return self.file_move_cursor(1, false);
        };
        let Some(index) = rows.iter().position(|row| row.path == cursor) else {
            return false;
        };
        if !rows[index].is_dir {
            return true;
        }
        if !self.expanded_dirs_contains(&cursor) {
            self.toggle_dir(&cursor);
        } else if rows
            .get(index + 1)
            .is_some_and(|row| row.depth > rows[index].depth)
        {
            let path = rows[index + 1].path.clone();
            self.file_select(&path, SelectMode::Single);
            self.scroll_file_cursor_into_view(index + 1);
        }
        true
    }

    fn file_key_left(&mut self) -> bool {
        let rows = self.file_rows();
        let Some(cursor) = self.files.tree.explorer.cursor.clone() else {
            return false;
        };
        let Some(index) = rows.iter().position(|row| row.path == cursor) else {
            return false;
        };
        if rows[index].is_dir && self.expanded_dirs_contains(&cursor) {
            self.toggle_dir(&cursor);
            return true;
        }
        let depth = rows[index].depth;
        if let Some(parent) = rows[..index].iter().rposition(|row| row.depth < depth) {
            let path = rows[parent].path.clone();
            self.file_select(&path, SelectMode::Single);
            self.scroll_file_cursor_into_view(parent);
        }
        true
    }

    fn scroll_file_cursor_into_view(&mut self, index: usize) {
        let rows = self.file_rows().len();
        let visible = rows.saturating_sub(self.max_files_scroll()).max(1);
        if index < self.layout.files_scroll {
            self.layout.files_scroll = index;
        } else if index >= self.layout.files_scroll + visible {
            self.layout.files_scroll = index + 1 - visible;
        }
    }

    pub(crate) fn menu_selection_or_cursor(&self) -> Vec<String> {
        if !self.files.tree.explorer.selected.is_empty() {
            self.files.tree.explorer.selected.clone()
        } else {
            self.files
                .tree
                .explorer
                .cursor
                .clone()
                .into_iter()
                .collect()
        }
    }
}

fn inline_chord(inline: &mut InlineEdit, chord: Chord) -> bool {
    if chord.mods.cmd && chord.key == ChordKey::Char('a') && !chord.mods.shift {
        inline.field.select_all();
        return true;
    }
    if chord.mods.cmd && chord.key == ChordKey::Char('z') && !chord.mods.alt {
        if chord.mods.shift {
            inline.field.redo();
        } else {
            inline.field.undo();
        }
        return true;
    }
    if chord.mods.cmd && chord.key == ChordKey::Char('c') && !chord.mods.shift && !chord.mods.alt {
        if let Some(text) = inline.field.copy() {
            let _ = text;
        }
        return true;
    }
    false
}

fn range_paths(
    rows: &[super::super::FileTreeEntry],
    anchor: Option<&str>,
    to: &str,
) -> Vec<String> {
    let Some(anchor) = anchor else {
        return vec![to.to_owned()];
    };
    let from = rows.iter().position(|row| row.path == anchor);
    let end = rows.iter().position(|row| row.path == to);
    match (from, end) {
        (Some(from), Some(end)) => {
            let (lo, hi) = if from <= end {
                (from, end)
            } else {
                (end, from)
            };
            rows[lo..=hi].iter().map(|row| row.path.clone()).collect()
        }
        _ => vec![to.to_owned()],
    }
}
