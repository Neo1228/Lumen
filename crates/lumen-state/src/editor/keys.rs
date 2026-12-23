//! Editor keys: chords, plain keys, vim, and the pure edit helpers they use.

use lumen_input::{Chord, ChordKey, KeyInput};

use lumen_core::textfield::{TextField, boundary};

use super::*;
use crate::State;
use crate::status::StatusMessage;

impl State {
    // ---- keys ---------------------------------------------------------------------------------

    /// Modifier chords while editing. Cmd+S saves in every mode; the rest need the plain editor.
    pub(crate) fn editor_chord(&mut self, chord: Chord) -> bool {
        let mods = chord.mods;
        if chord.key == ChordKey::Char('s') && mods.cmd && !mods.alt {
            self.save_editor(mods.shift);
            return true;
        }
        if self.find_chord(chord) {
            return true;
        }
        if mods.cmd && mods.alt && !mods.shift && self.lsp_chord(chord.key) {
            return true;
        }
        if chord.key == ChordKey::Char('/') && mods.cmd && !mods.alt && !mods.shift {
            self.toggle_comment();
            return true;
        }
        if self.vim_mode {
            return self.vim_chord(chord);
        }
        let (shift, alt, cmd) = (mods.shift, mods.alt, mods.cmd);
        if cmd && !alt && !shift && chord.key == ChordKey::Char('d') {
            self.multi_select_next_occurrence();
            return true;
        }
        if cmd && alt && !shift && matches!(chord.key, ChordKey::Up | ChordKey::Down) {
            self.multi_add_cursor_vertical(chord.key == ChordKey::Down);
            return true;
        }
        let handled = self.edit_buffer(|field| match chord.key {
            ChordKey::Left | ChordKey::Right => {
                let right = chord.key == ChordKey::Right;
                match (cmd, alt) {
                    (true, _) => {
                        if right {
                            field.move_line_end(shift)
                        } else {
                            field.move_line_start(shift)
                        }
                    }
                    (false, true) => {
                        if right {
                            field.move_word_right(shift)
                        } else {
                            field.move_word_left(shift)
                        }
                    }
                    _ => {
                        if right {
                            field.move_right(shift)
                        } else {
                            field.move_left(shift)
                        }
                    }
                }
                true
            }
            ChordKey::Up | ChordKey::Down => {
                let down = chord.key == ChordKey::Down;
                if cmd {
                    if down {
                        field.move_doc_end(shift)
                    } else {
                        field.move_doc_start(shift)
                    }
                } else if alt {
                    return false;
                } else {
                    let moved = if down {
                        field.move_down(shift)
                    } else {
                        field.move_up(shift)
                    };
                    if !moved {
                        if down {
                            field.move_doc_end(shift)
                        } else {
                            field.move_doc_start(shift)
                        }
                    }
                }
                true
            }
            ChordKey::Home | ChordKey::End => {
                let end = chord.key == ChordKey::End;
                match (cmd, end) {
                    (true, true) => field.move_doc_end(shift),
                    (true, false) => field.move_doc_start(shift),
                    (false, true) => field.move_line_end(shift),
                    (false, false) => field.move_line_start(shift),
                }
                true
            }
            ChordKey::PageUp | ChordKey::PageDown => false,
            ChordKey::Backspace if cmd => field.delete_to_line_start(),
            ChordKey::Backspace if alt => field.delete_word_back(),
            ChordKey::Delete if cmd => field.delete_to_line_end(),
            ChordKey::Delete if alt => field.delete_word_forward(),
            ChordKey::Enter if !cmd && !alt => false,
            ChordKey::Enter => {
                field.move_doc_end(false);
                false
            }
            _ => false,
        });
        handled.unwrap_or(false)
    }

    /// Cmd+Opt chords for the language server: definition (d), hover (i), rename (n), completion
    /// (k), references (r), code actions (a), outline (o), workspace symbols (s), implementation
    /// (m), type definition (y), signature help (h), problems (p).
    fn lsp_chord(&mut self, key: ChordKey) -> bool {
        match key {
            ChordKey::Char('d') => self.lsp_definition(),
            ChordKey::Char('i') => self.lsp_hover(),
            ChordKey::Char('n') => self.lsp_rename_command(""),
            ChordKey::Char('k') => self.lsp_complete(None),
            ChordKey::Char('r') => self.lsp_references(),
            ChordKey::Char('a') => self.lsp_code_actions(),
            ChordKey::Char('o') => self.lsp_outline(),
            ChordKey::Char('s') => self.lsp_workspace_symbols(""),
            ChordKey::Char('m') => self.lsp_implementation(),
            ChordKey::Char('y') => self.lsp_type_definition(),
            ChordKey::Char('h') => self.lsp_signature_command(),
            ChordKey::Char('p') => self.toggle_problems(),
            ChordKey::Char('b') => self.toggle_breakpoint_at_caret(),
            ChordKey::Char('c') => self.handle_debug_command("continue"),
            ChordKey::Char('t') => self.handle_debug_command("panel"),
            _ => return false,
        }
        true
    }

    pub(crate) fn handle_editor_key(&mut self, key: &KeyInput) -> bool {
        if !self.edit_mode || self.editor.is_none() {
            return false;
        }
        if self.debug_console_key(key) {
            return true;
        }
        if self.tools.lsp_x.menu.is_some() && self.lsp_menu_key(key) {
            return true;
        }
        if self.tools.bar.is_some() && self.bar_key(key) {
            return true;
        }
        if self.tools.lsp_x.signature.is_some() && self.lsp_signature_key(key) {
            return true;
        }
        if self.tools.hover.take().is_some() && matches!(key, KeyInput::Escape) {
            return true;
        }
        if self.tools.completion.is_some() && self.completion_key(key) {
            return true;
        }
        match key {
            KeyInput::Undo if self.vim_mode => {
                self.vim_undo_redo(false);
                return true;
            }
            KeyInput::Redo if self.vim_mode => {
                self.vim_undo_redo(true);
                return true;
            }
            KeyInput::Undo => {
                if self.multi_undo(false) {
                    return true;
                }
                if self.edit_buffer(|field| field.undo()) != Some(true) {
                    self.status = StatusMessage::info(crate::status::nothing_to_undo());
                }
                return true;
            }
            KeyInput::Redo => {
                if self.multi_undo(true) {
                    return true;
                }
                if self.edit_buffer(|field| field.redo()) != Some(true) {
                    self.status = StatusMessage::info(crate::status::nothing_to_redo());
                }
                return true;
            }
            KeyInput::SelectAll => {
                self.edit_buffer(TextField::select_all);
                self.status =
                    StatusMessage::info(crate::i18n::tr("state.msg.selected_all_editor_text"));
                return true;
            }
            KeyInput::Cut => {
                let selected = self
                    .edit_buffer(|field| field.copy().map(str::to_owned))
                    .flatten();
                match selected {
                    Some(text) if self.clipboard_set(&text) => {
                        self.edit_buffer(|field| field.cut());
                        self.status = StatusMessage::success(crate::i18n::tr(
                            "state.msg.cut_editor_selection",
                        ));
                    }
                    Some(_) => {
                        self.status = StatusMessage::info(crate::status::clipboard_selection_kept())
                    }
                    None => {
                        self.status = StatusMessage::error(crate::i18n::tr(
                            "state.msg.nothing_selected_to_cut",
                        ))
                    }
                }
                return true;
            }
            KeyInput::Copy => {
                let selected = self
                    .edit_buffer(|field| field.copy().map(str::to_owned))
                    .flatten();
                let (text, what) = match selected {
                    Some(text) => (text, crate::i18n::tr("korean.msg.editor_selection")),
                    None => (
                        self.editor
                            .as_ref()
                            .map(|e| e.text.clone())
                            .unwrap_or_default(),
                        crate::i18n::tr("korean.msg.editor_buffer"),
                    ),
                };
                self.status = StatusMessage::from(if self.clipboard_set(&text) {
                    crate::i18n::tr_args(
                        "state.msg.copied_what",
                        &[(
                            "what",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&what)),
                        )],
                    )
                } else {
                    crate::status::copy_failed().to_owned()
                });
                return true;
            }
            _ => {}
        }
        if self.vim_mode {
            return self.handle_vim_key(key);
        }
        self.handle_plain_editor_key(key)
    }

    pub(super) fn handle_plain_editor_key(&mut self, key: &KeyInput) -> bool {
        if self.multi_editor_key(key) || self.block_editor_key(key) {
            return true;
        }
        match key {
            KeyInput::Text(text) => {
                self.tools.preedit.clear();
                self.note_edit_time();
                let unit = self.tools.indent.unit();
                let language = self.editor_language();
                self.edit_buffer(|field| insert_typed(field, text, &unit, language));
                self.lsp_after_typing(text.chars().next_back());
            }
            KeyInput::Preedit(text) => self.tools.preedit.clone_from(text),
            KeyInput::Backspace => {
                self.note_edit_time();
                self.edit_buffer(backspace_pair);
                self.lsp_after_typing(None);
            }
            KeyInput::Delete => {
                self.note_edit_time();
                self.edit_buffer(|field| field.delete_forward());
                self.lsp_after_typing(None);
            }
            KeyInput::Enter | KeyInput::Newline => {
                let unit = self.tools.indent.unit();
                let colon = lumen_editor::indent::colon_blocks(self.editor_language());
                self.edit_buffer(|field| editor_newline(field, &unit, colon));
            }
            KeyInput::Tab => {
                let unit = self.tools.indent.unit();
                self.edit_buffer(|field| reindent(field, false, &unit));
            }
            KeyInput::BackTab => {
                let unit = self.tools.indent.unit();
                self.edit_buffer(|field| reindent(field, true, &unit));
            }
            KeyInput::Left => {
                self.edit_buffer(|field| field.move_left(false));
            }
            KeyInput::Right => {
                self.edit_buffer(|field| field.move_right(false));
            }
            KeyInput::Up => {
                self.edit_buffer(|field| {
                    if !field.move_up(false) {
                        field.move_doc_start(false);
                    }
                });
            }
            KeyInput::Down => {
                self.edit_buffer(|field| {
                    if !field.move_down(false) {
                        field.move_doc_end(false);
                    }
                });
            }
            KeyInput::Home => {
                self.edit_buffer(|field| field.move_line_start(false));
            }
            KeyInput::End => {
                self.edit_buffer(|field| field.move_line_end(false));
            }
            KeyInput::PageUp | KeyInput::PageDown => {
                let up = matches!(key, KeyInput::PageUp);
                self.edit_buffer(|field| {
                    for _ in 0..20 {
                        let moved = if up {
                            field.move_up(false)
                        } else {
                            field.move_down(false)
                        };
                        if !moved {
                            break;
                        }
                    }
                });
            }
            KeyInput::Escape => {
                let selected = self.editor.as_ref().is_some_and(|e| e.anchor.is_some());
                if selected {
                    self.edit_buffer(TextField::collapse);
                } else if !self.guard_unsaved(PendingAction::LeaveEdit) {
                    self.exit_edit_mode();
                }
            }
            _ => return false,
        }
        true
    }
}

/// Typed text in the plain editor: auto-close pairs, wrap a selection in a pair, step over a
/// closer, and dedent a closing bracket on an indent-only line.
fn insert_typed(field: &mut TextField, text: &str, unit: &str, language: &str) -> bool {
    let mut chars = text.chars();
    let (Some(ch), None) = (chars.next(), chars.next()) else {
        return field.insert(text);
    };
    let typed = ch.to_string();
    if field.has_selection()
        && let Some(closer) = lumen_editor::indent::pair_for(ch)
        && let Some(range) = field.selection()
    {
        let selected = field.text()[range.clone()].to_owned();
        let wrapped = format!("{ch}{selected}{closer}");
        field.select(range.clone());
        let done = field.insert(&wrapped);
        let inner = range.start + ch.len_utf8();
        field.select(inner..inner + selected.len());
        return done;
    }
    if !field.has_selection() {
        let caret = field.caret();
        let prev = field.text()[..caret].chars().next_back();
        let next = field.text()[caret..].chars().next();
        if lumen_editor::indent::skips_over(ch, next) {
            field.move_to(caret + ch.len_utf8(), false);
            return false;
        }
        if let Some(closer) = lumen_editor::indent::pair_for(ch)
            && lumen_editor::indent::should_auto_close(ch, prev, next, language)
        {
            let done = field.insert(&format!("{ch}{closer}"));
            field.move_to(caret + ch.len_utf8(), false);
            return done;
        }
    }
    if matches!(ch, '}' | ')' | ']') && !field.has_selection() {
        let start = boundary::line_start(field.text(), field.caret());
        let before = &field.text()[start..field.caret()];
        if let Some(strip) = lumen_editor::indent::dedent_for_closer(before, unit) {
            field.delete_to(field.caret() - strip);
        }
    }
    field.insert(&typed)
}

/// Backspace in the plain editor: an empty pair loses both characters at once.
fn backspace_pair(field: &mut TextField) -> bool {
    if !field.has_selection() {
        let caret = field.caret();
        let prev = field.text()[..caret].chars().next_back();
        let next = field.text()[caret..].chars().next();
        if lumen_editor::indent::deletes_pair_backspace(prev, next) {
            let start = caret - prev.map_or(0, char::len_utf8);
            let end = caret + next.map_or(0, char::len_utf8);
            field.select(start..end);
            return field.backspace();
        }
    }
    field.backspace()
}

/// Enter in the editor: a line break that keeps the current line's indentation, goes one level
/// deeper after an opening bracket, and puts the closing bracket on its own line when the caret
/// sits between a pair.
pub(super) fn editor_newline(field: &mut TextField, unit: &str, colon_blocks: bool) -> bool {
    let (insert, caret_in) =
        lumen_editor::indent::newline_with_indent(field.text(), field.caret(), unit, colon_blocks);
    let selection_start = field.selection().map_or(field.caret(), |r| r.start);
    let done = field.insert(&insert);
    field.move_to(selection_start + caret_in, false);
    done
}

/// Tab / Shift+Tab: indent or outdent the selected lines (or just insert two spaces / outdent the
/// current line) as one undo step.
pub(super) fn reindent(field: &mut TextField, outdent: bool, unit: &str) -> bool {
    let selection = field.selection();
    let multi_line = selection
        .as_ref()
        .is_some_and(|range| field.text()[range.clone()].contains('\n'));
    if !outdent && !multi_line {
        return field.insert(unit);
    }
    let text = field.text();
    let caret = field.caret();
    let (from, to) = match &selection {
        Some(range) => {
            let end = if range.end > range.start && text[..range.end].ends_with('\n') {
                range.end - 1
            } else {
                range.end
            };
            (range.start, end)
        }
        None => (caret, caret),
    };
    let start = boundary::line_start(text, from);
    let end = boundary::line_end(text, to);
    let block = &text[start..end];
    let mut changed = false;
    let rebuilt: Vec<String> = block
        .split('\n')
        .map(|line| {
            if outdent {
                let strip = if line.starts_with('\t') {
                    1
                } else {
                    line.chars()
                        .take(unit.len())
                        .take_while(|ch| *ch == ' ')
                        .count()
                };
                if strip > 0 {
                    changed = true;
                }
                line[strip..].to_owned()
            } else if line.is_empty() {
                String::new()
            } else {
                changed = true;
                format!("{unit}{line}")
            }
        })
        .collect();
    if !changed {
        return false;
    }
    let new_block = rebuilt.join("\n");
    let delta = new_block.len() as isize - block.len() as isize;
    field.select(start..end);
    let done = field.insert(&new_block);
    if selection.is_some() {
        field.select(start..(end as isize + delta).max(start as isize) as usize);
    } else {
        let line_delta = delta;
        let target = (caret as isize + line_delta).max(start as isize) as usize;
        field.move_to(target, false);
    }
    done
}
