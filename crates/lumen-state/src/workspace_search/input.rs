//! Keys for the workspace search panel: field editing, focus cycling, result navigation and
//! Escape. Fields track focus through `State::composer.fields.kb_focus`, like Source Control's fields.

use lumen_core::textfield::TextField;
use lumen_input::{Chord, ChordKey, KeyInput};

use crate::composer_field::field::edit_field_key;

use crate::State;
use crate::git::InspectorTab;
use crate::status::StatusMessage;

/// A text field of the search panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchField {
    Query,
    Include,
    Exclude,
    Replace,
}

impl SearchField {
    pub const KEYS: [(&'static str, Self); 4] = [
        ("search.field.query", Self::Query),
        ("search.field.include", Self::Include),
        ("search.field.exclude", Self::Exclude),
        ("search.field.replace", Self::Replace),
    ];

    pub fn key(self) -> &'static str {
        Self::KEYS
            .iter()
            .find(|(_, field)| *field == self)
            .map_or("search.field", |(key, _)| key)
    }

    pub fn placeholder(self) -> &'static str {
        match self {
            Self::Query => "Search workspace",
            Self::Include => "e.g. *.ts, src/**",
            Self::Exclude => "e.g. *.min.js, dist/**",
            Self::Replace => "Replace with",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Query => "Search workspace",
            Self::Include => "files to include",
            Self::Exclude => "files to exclude",
            Self::Replace => "Replace with",
        }
    }
}

impl State {
    /// Keys the search panel owns while it is visible. `true` when consumed.
    pub(crate) fn search_panel_key(&mut self, key: &KeyInput) -> bool {
        if !self.layout.inspector_open || self.inspector_tab() != InspectorTab::Search {
            return false;
        }
        if let Some(field) = self.search_field_focused() {
            return self.search_field_key(field, key);
        }
        if self.composer.fields.kb_focus.as_deref() == Some("inspector.tab.search")
            && matches!(key, KeyInput::Text(_) | KeyInput::Enter)
        {
            self.composer.fields.kb_focus = Some(SearchField::Query.key().to_owned());
            return self.search_field_key(SearchField::Query, key);
        }
        let on_search_control = self
            .composer
            .fields
            .kb_focus
            .as_deref()
            .is_some_and(|key| key.starts_with("search."));
        if !on_search_control {
            return false;
        }
        match key {
            KeyInput::Up => self.files.search_panel.search_move_active(-1),
            KeyInput::Down => self.files.search_panel.search_move_active(1),
            KeyInput::Enter => self.search_open_active(),
            KeyInput::Escape => {
                if self.files.search_panel.active.take().is_some() {
                    return true;
                }
                self.set_inspector_tab(InspectorTab::Files);
                self.composer.fields.kb_focus = None;
            }
            _ => return false,
        }
        true
    }

    fn search_field_key(&mut self, field: SearchField, key: &KeyInput) -> bool {
        match key {
            KeyInput::Text(_)
            | KeyInput::Preedit(_)
            | KeyInput::Backspace
            | KeyInput::Delete
            | KeyInput::Left
            | KeyInput::Right
            | KeyInput::Home
            | KeyInput::End => {
                self.search_edit(field, |f| {
                    edit_field_key(f, key);
                });
            }
            KeyInput::SelectAll => self.search_edit(field, TextField::select_all),
            KeyInput::Undo => self.search_edit(field, |f| {
                f.undo();
            }),
            KeyInput::Redo => self.search_edit(field, |f| {
                f.redo();
            }),
            KeyInput::Copy => {
                if !self.search_copy(field) {
                    self.status =
                        StatusMessage::info(lumen_i18n::tr("state.msg.select_text_to_copy"));
                }
            }
            KeyInput::Cut => {
                if self.search_copy(field) {
                    self.search_edit(field, |f| {
                        f.cut();
                    });
                }
            }
            KeyInput::Enter => self.search_enter(field),
            KeyInput::Tab => self.search_cycle_field(field, 1),
            KeyInput::BackTab => self.search_cycle_field(field, -1),
            KeyInput::Up => self.files.search_panel.search_move_active(-1),
            KeyInput::Down => self.files.search_panel.search_move_active(1),
            KeyInput::Escape => self.search_escape_field(field),
            KeyInput::Paste => {}
            _ => return false,
        }
        true
    }

    fn search_copy(&mut self, field: SearchField) -> bool {
        let Some(text) = self.search_field(field).copy().map(str::to_owned) else {
            return false;
        };
        self.status = StatusMessage::from(if self.clipboard_set(&text) {
            crate::status::copied_selection()
        } else {
            crate::status::copy_failed()
        });
        true
    }

    fn search_enter(&mut self, field: SearchField) {
        match field {
            SearchField::Query | SearchField::Include | SearchField::Exclude => {
                if self.files.search_panel.active.is_some() && field == SearchField::Query {
                    self.search_open_active();
                } else {
                    self.restart_search();
                }
            }
            SearchField::Replace => {}
        }
    }

    fn search_cycle_field(&mut self, field: SearchField, step: isize) {
        let order: Vec<SearchField> = SearchField::KEYS
            .iter()
            .map(|(_, field)| *field)
            .filter(|field| *field != SearchField::Replace || self.files.search_panel.replace_open)
            .filter(|field| {
                self.files.search_panel.filters_open
                    || !matches!(field, SearchField::Include | SearchField::Exclude)
            })
            .collect();
        let Some(index) = order.iter().position(|item| *item == field) else {
            return;
        };
        let next = (index as isize + step).rem_euclid(order.len() as isize) as usize;
        if let Some(next) = order.get(next) {
            self.composer.fields.kb_focus = Some(next.key().to_owned());
        }
    }

    fn search_escape_field(&mut self, field: SearchField) {
        if !self.search_field(field).preedit().is_empty() {
            self.files
                .search_panel
                .search_field_mut(field)
                .set_preedit("");
            return;
        }
        if field == SearchField::Replace && self.files.search_panel.replace_open {
            self.files.search_panel.replace_open = false;
            self.files.search_panel.preview = false;
            self.files.search_panel.bump_layout();
            self.composer.fields.kb_focus = Some(SearchField::Query.key().to_owned());
        } else {
            // Hand keys to the result list (Up/Down/Enter) without a runtime focus target.
            self.composer.fields.kb_focus = Some("search.results".to_owned());
        }
    }

    /// Edit a field, then re-run the search when the field shapes the query.
    fn search_edit<R>(&mut self, field: SearchField, edit: impl FnOnce(&mut TextField) -> R) -> R {
        let before = self.files.search_panel.replacement.revision();
        let out = edit(self.files.search_panel.search_field_mut(field));
        // A structural rewrite is computed by the scan, so its text is part of the query.
        let rewrite_changed = self.files.search_panel.structural
            && self.files.search_panel.replacement.revision() != before;
        if field != SearchField::Replace || rewrite_changed {
            self.search_after_edit();
        } else {
            self.files.search_panel.bump_layout();
        }
        out
    }

    pub(crate) fn search_after_edit(&mut self) {
        if self.files.search_panel.query.text().trim().is_empty() {
            self.files.search_panel.scheduled = None;
            self.files.search_panel.cancel_search_job();
            self.files.search_panel.results.clear();
            self.files.search_panel.collapsed.clear();
            self.files.search_panel.summary = None;
            self.files.search_panel.active = None;
            self.files.search_panel.phase = super::SearchPhase::Idle;
            self.files.search_panel.bump_layout();
        } else {
            self.schedule_search_after_edit();
        }
    }

    /// A chord (Shift/Alt/Cmd) for the focused search field. `true` when consumed.
    pub(crate) fn search_panel_chord(&mut self, chord: Chord) -> bool {
        let Some(field) = self.search_field_focused() else {
            return false;
        };
        let (shift, alt, cmd) = (chord.mods.shift, chord.mods.alt, chord.mods.cmd);
        match chord.key {
            ChordKey::Char('a') if cmd && !alt => {
                self.search_edit(field, |f| f.select_all());
            }
            ChordKey::Char('c') if cmd && !alt => {
                self.paste_or_copy(field, false);
            }
            ChordKey::Char('x') if cmd && !alt => {
                self.paste_or_copy(field, true);
            }
            ChordKey::Char('z') if cmd && !alt => {
                self.search_edit(field, |f| {
                    if shift {
                        f.redo();
                    } else {
                        f.undo();
                    }
                });
            }
            ChordKey::Left | ChordKey::Right => {
                let right = chord.key == ChordKey::Right;
                self.search_edit(field, |f| match (cmd, alt, right) {
                    (true, _, true) => f.move_line_end(shift),
                    (true, _, false) => f.move_line_start(shift),
                    (false, true, true) => f.move_word_right(shift),
                    (false, true, false) => f.move_word_left(shift),
                    (false, false, true) => f.move_right(shift),
                    (false, false, false) => f.move_left(shift),
                });
            }
            ChordKey::Home => self.search_edit(field, |f| f.move_line_start(shift)),
            ChordKey::End => self.search_edit(field, |f| f.move_line_end(shift)),
            ChordKey::Backspace if alt => self.search_edit(field, |f| {
                f.delete_word_back();
            }),
            ChordKey::Backspace if cmd => self.search_edit(field, |f| {
                f.delete_to_line_start();
            }),
            ChordKey::Delete if alt => self.search_edit(field, |f| {
                f.delete_word_forward();
            }),
            ChordKey::Delete if cmd => self.search_edit(field, |f| {
                f.delete_to_line_end();
            }),
            _ => return false,
        }
        true
    }

    fn paste_or_copy(&mut self, field: SearchField, cut: bool) {
        if !self.search_copy(field) {
            if !cut {
                self.status = StatusMessage::info(lumen_i18n::tr("state.msg.select_text_to_copy"));
            }
            return;
        }
        if cut {
            self.search_edit(field, |f| {
                f.cut();
            });
        }
    }
}
