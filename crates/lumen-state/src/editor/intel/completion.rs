//! Completion popup: candidates, filtering, resolve requests and insertion.

use std::ops::Range;

use lumen_input::KeyInput;
use serde_json::json;

use lumen_editor::lsp::results::{CompletionItem, TextEdit};
use lumen_editor::lsp::{Kind, position_to_offset};

use super::super::*;
use super::helpers::{is_subsequence, line_col_of, word_start_before};
use super::model::{
    COMPLETION_ROWS, Candidate, CompletionRow, CompletionState, CompletionView, is_word_char,
    kind_letter,
};
use crate::State;

impl State {
    // ---- completion ----------------------------------------------------------------------------

    pub(crate) fn lsp_complete(&mut self, trigger: Option<char>) {
        let Some(path) = self.lsp_require("completion", |c| c.completion.is_some()) else {
            return;
        };
        let (offset, token) = (
            self.code.editor.as_ref().map_or(0, |e| e.cursor),
            self.rev_token(),
        );
        let context = match trigger {
            Some(ch) => json!({"triggerKind": 2, "triggerCharacter": ch.to_string()}),
            None => json!({"triggerKind": 1}),
        };
        if let Some(session) = self.code.tools.lsp.as_mut() {
            session.request(Kind::Completion, &path, offset, context, token);
        }
    }

    /// Called after a character was typed: refilter, close, or ask the server.
    pub(crate) fn lsp_after_typing(&mut self, ch: Option<char>) {
        self.lsp_signature_after_typing(ch);
        if self
            .lsp_caps()
            .and_then(|c| c.completion.as_ref())
            .is_none()
        {
            return;
        }
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let caret = editor.cursor;
        let word_start = word_start_before(&editor.text, caret);
        let typed_len = editor.text[word_start..caret].chars().count();
        let triggers = self
            .lsp_caps()
            .and_then(|c| c.completion.as_ref())
            .map(|c| c.triggers.clone())
            .unwrap_or_default();
        match ch {
            Some(ch) if triggers.contains(&ch) => self.lsp_complete(Some(ch)),
            Some(ch) if is_word_char(ch) => {
                if self.code.tools.completion.is_some() {
                    self.refilter_completion();
                } else if typed_len >= 2 {
                    self.lsp_complete(None);
                }
            }
            Some(_) => self.code.tools.completion = None,
            None => {
                if self.code.tools.completion.is_some() {
                    self.refilter_completion();
                }
            }
        }
    }

    fn make_candidates(&self, items: Vec<CompletionItem>) -> Vec<Candidate> {
        let enc = self.code.tools.lsp_encoding;
        let Some(editor) = self.code.editor.as_ref() else {
            return Vec::new();
        };
        let text = &editor.text;
        let offset = |p: (u32, u32)| position_to_offset(text, p.0, p.1, enc);
        items
            .into_iter()
            .map(|item| {
                let (new_text, start) = match &item.edit {
                    Some(edit) => (edit.new_text.clone(), Some(offset(edit.start))),
                    None => (item.insert.clone(), None),
                };
                Candidate {
                    label: item.label,
                    detail: item.detail,
                    kind: item.kind,
                    filter: item.filter,
                    sort: item.sort,
                    text: new_text,
                    caret: item.caret,
                    caret_end: item.caret_end,
                    start,
                    extra: item
                        .extra_edits
                        .iter()
                        .map(|e: &TextEdit| (offset(e.start)..offset(e.end), e.new_text.clone()))
                        .collect(),
                    documentation: item.documentation,
                    raw: item.raw,
                    resolved: false,
                }
            })
            .collect()
    }

    pub(super) fn show_completion(&mut self, items: Vec<CompletionItem>) {
        let candidates = self.make_candidates(items);
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let caret = editor.cursor;
        let word_start = candidates
            .iter()
            .find_map(|c| c.start)
            .unwrap_or_else(|| word_start_before(&editor.text, caret));
        let (line, col) = line_col_of(&editor.text, word_start);
        self.code.tools.completion = Some(CompletionState {
            items: candidates,
            visible: Vec::new(),
            selected: 0,
            word_start,
            line,
            col,
        });
        self.refilter_completion();
    }

    fn refilter_completion(&mut self) {
        let (Some(editor), Some(state)) = (
            self.code.editor.as_ref(),
            self.code.tools.completion.as_mut(),
        ) else {
            return;
        };
        if editor.cursor < state.word_start
            || editor.text.get(state.word_start..editor.cursor).is_none()
        {
            self.code.tools.completion = None;
            return;
        }
        let typed = editor.text[state.word_start..editor.cursor].to_lowercase();
        if typed.contains(char::is_whitespace) {
            self.code.tools.completion = None;
            return;
        }
        let mut scored: Vec<(u8, &str, usize)> = state
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                let filter = item.filter.to_lowercase();
                let rank = if typed.is_empty() || filter.starts_with(&typed) {
                    0
                } else if filter.contains(&typed) {
                    1
                } else if is_subsequence(&typed, &filter) {
                    2
                } else {
                    return None;
                };
                Some((rank, item.sort.as_str(), i))
            })
            .collect();
        scored.sort();
        state.visible = scored.into_iter().map(|(_, _, i)| i).collect();
        state.selected = state.selected.min(state.visible.len().saturating_sub(1));
        if state.visible.is_empty() {
            self.code.tools.completion = None;
            return;
        }
        self.resolve_selected();
    }

    /// Ask the server for the documentation of the selected row once.
    fn resolve_selected(&mut self) {
        let wants_resolve = self
            .lsp_caps()
            .and_then(|c| c.completion.as_ref())
            .is_some_and(|c| c.resolve);
        let Some(state) = self.code.tools.completion.as_ref() else {
            return;
        };
        let Some(&index) = state.visible.get(state.selected) else {
            return;
        };
        let item = &state.items[index];
        if !wants_resolve || item.resolved {
            return;
        }
        let raw = item.raw.clone();
        let Some(path) = self.editor_abs_path() else {
            return;
        };
        let token = index as u64;
        if let Some(session) = self.code.tools.lsp.as_mut() {
            session.request(Kind::CompletionResolve, &path, 0, raw, token);
        }
    }

    pub fn editor_completion(&self) -> Option<CompletionView> {
        let state = self.code.tools.completion.as_ref()?;
        let first = state
            .selected
            .saturating_sub(COMPLETION_ROWS - 1)
            .min(state.selected.saturating_sub(COMPLETION_ROWS / 2));
        let rows = state
            .visible
            .iter()
            .enumerate()
            .skip(first)
            .take(COMPLETION_ROWS)
            .map(|(row, &i)| CompletionRow {
                label: state.items[i].label.clone(),
                detail: state.items[i].detail.clone(),
                kind: kind_letter(state.items[i].kind),
                selected: row == state.selected,
            })
            .collect();
        let documentation = state
            .visible
            .get(state.selected)
            .and_then(|&i| state.items[i].documentation.clone());
        Some(CompletionView {
            rows,
            line: state.line,
            col: state.col,
            documentation,
            total: state.visible.len(),
        })
    }

    /// Keys while the popup is open. Returns whether the key was consumed.
    pub(crate) fn completion_key(&mut self, key: &KeyInput) -> bool {
        let Some(state) = self.code.tools.completion.as_mut() else {
            return false;
        };
        let last = state.visible.len().saturating_sub(1);
        match key {
            KeyInput::Down => {
                state.selected = if state.selected >= last {
                    0
                } else {
                    state.selected + 1
                };
                self.resolve_selected();
            }
            KeyInput::Up => {
                state.selected = if state.selected == 0 {
                    last
                } else {
                    state.selected - 1
                };
                self.resolve_selected();
            }
            KeyInput::PageDown => {
                state.selected = (state.selected + COMPLETION_ROWS).min(last);
                self.resolve_selected();
            }
            KeyInput::PageUp => {
                state.selected = state.selected.saturating_sub(COMPLETION_ROWS);
                self.resolve_selected();
            }
            KeyInput::Tab | KeyInput::Enter => self.accept_completion(),
            KeyInput::Escape => self.code.tools.completion = None,
            KeyInput::Text(_) | KeyInput::Backspace | KeyInput::Delete | KeyInput::Preedit(_) => {
                return false;
            }
            _ => {
                self.code.tools.completion = None;
                return false;
            }
        }
        true
    }

    fn accept_completion(&mut self) {
        let Some(state) = self.code.tools.completion.take() else {
            return;
        };
        let Some(&index) = state.visible.get(state.selected) else {
            return;
        };
        let item = state.items[index].clone();
        let Some(editor) = self.code.editor.as_ref() else {
            return;
        };
        let end = editor.cursor;
        let start = item.start.unwrap_or(state.word_start).min(end);
        let mut text = item.text.clone();
        if text.is_empty() {
            text = item.label.clone();
        }
        let caret_in = item.caret.unwrap_or(text.len());
        let select_len = item
            .caret_end
            .zip(item.caret)
            .map_or(0, |(end, start)| end.saturating_sub(start));
        let original = editor.text.clone();
        let label = item.label.clone();
        if item.extra.is_empty() {
            self.replace_range(start..end, &text);
            self.set_caret(start + caret_in);
        } else {
            // Auto-import style edits elsewhere in the file: one combined replacement.
            let mut edits: Vec<(Range<usize>, String)> = item.extra.clone();
            edits.push((start..end, text.clone()));
            edits.sort_by_key(|(range, _)| range.start);
            let shift: isize = item
                .extra
                .iter()
                .filter(|(range, _)| range.end <= start)
                .map(|(range, t)| t.len() as isize - (range.end - range.start) as isize)
                .sum();
            let mut out = String::with_capacity(original.len() + 64);
            let mut copied = 0;
            let mut ok = true;
            for (range, t) in &edits {
                if range.start < copied || range.end > original.len() {
                    ok = false;
                    break;
                }
                out.push_str(&original[copied..range.start]);
                out.push_str(t);
                copied = range.end;
            }
            if ok {
                out.push_str(&original[copied..]);
                let len = original.len();
                self.replace_range(0..len, &out);
                self.set_caret(((start + caret_in) as isize + shift).max(0) as usize);
            } else {
                self.replace_range(start..end, &text);
                self.set_caret(start + caret_in);
            }
        }
        if select_len > 0 {
            let at = self.code.editor.as_ref().map_or(0, |e| e.cursor);
            self.select_range(at, at + select_len);
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.inserted_label",
            &[(
                "label",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&label)),
            )],
        ));
    }
}
