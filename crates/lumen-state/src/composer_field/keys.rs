//! Composer keys and chords on top of the shared text field.

use lumen_core::textfield::wrap::{Layout, layout};
use lumen_core::textfield::{RecallDir, TextField};
use lumen_input::{Chord, ChordKey, KeyInput};

use super::*;
use crate::State;
use crate::status::StatusMessage;

impl State {
    // ---- keys --------------------------------------------------------------------------------

    /// Plain (modifier-free) key for the composer. `true` when consumed.
    pub(crate) fn composer_key(&mut self, key: &KeyInput) -> bool {
        match key {
            KeyInput::Text(text) => {
                self.composer.preedit.clear();
                self.insert_draft(text);
                true
            }
            KeyInput::Newline => {
                self.insert_draft("\n");
                true
            }
            KeyInput::Backspace => {
                self.backspace_draft();
                true
            }
            KeyInput::Delete => {
                self.delete_draft();
                true
            }
            KeyInput::Left => {
                self.edit_draft(|field| field.move_left(false));
                true
            }
            KeyInput::Right => {
                self.edit_draft(|field| field.move_right(false));
                true
            }
            KeyInput::Home => {
                self.composer_line_edge(false, false);
                true
            }
            KeyInput::End => {
                self.composer_line_edge(true, false);
                true
            }
            KeyInput::Up => {
                self.composer_arrow(true);
                true
            }
            KeyInput::Down => {
                self.composer_arrow(false);
                true
            }
            KeyInput::Cut => {
                self.composer_cut();
                true
            }
            KeyInput::SelectAll => {
                self.edit_draft(TextField::select_all);
                true
            }
            _ => false,
        }
    }

    /// Copy the composer selection. `false` when nothing is selected (the caller falls back).
    pub(crate) fn composer_copy_selection(&mut self) -> bool {
        let selected = self.edit_draft(|field| field.copy().map(str::to_owned));
        let Some(selected) = selected else {
            return false;
        };
        self.status = StatusMessage::from(if self.clipboard_set(&selected) {
            crate::status::copied_selection().to_owned()
        } else {
            crate::status::copy_failed().to_owned()
        });
        true
    }

    pub(super) fn composer_cut(&mut self) {
        let selected = self.edit_draft(|field| field.copy().map(str::to_owned));
        let Some(selected) = selected else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.select_text_to_cut"));
            return;
        };
        if !self.clipboard_set(&selected) {
            self.status = StatusMessage::info(crate::status::clipboard_selection_kept());
            return;
        }
        self.edit_draft(|field| field.cut());
        self.status = StatusMessage::success(crate::i18n::tr("state.msg.cut_selection"));
    }

    /// Home/End at the visual line edge.
    pub(super) fn composer_line_edge(&mut self, end: bool, extend: bool) {
        let target = self.composer_layout_target(|lay, text, caret| {
            if end {
                lay.visual_end(text, lay.line_of(caret))
            } else {
                lay.visual_start(caret)
            }
        });
        self.edit_draft(|field| field.move_to(target, extend));
    }

    /// Wrapped layout of the plain draft (no preedit) at the composer's width.
    pub(super) fn draft_layout(&self) -> Layout {
        let width = self
            .composer_pane()
            .map_or(560.0, |(_, lane_w)| {
                lane_w - TEXT_INSET_X - TEXT_INSET_RIGHT
            })
            .max(40.0);
        layout(&self.composer.draft, width, &composer_measure)
    }

    pub(super) fn composer_layout_target(
        &self,
        pick: impl FnOnce(&Layout, &str, usize) -> usize,
    ) -> usize {
        let lay = self.draft_layout();
        let caret = crate::util::clamp_boundary(&self.composer.draft, self.composer.cursor);
        pick(&lay, &self.composer.draft, caret)
    }

    /// Move one visual line. `true` when the caret moved.
    pub(super) fn composer_vertical(&mut self, up: bool, extend: bool) -> bool {
        let lay = self.draft_layout();
        let caret = crate::util::clamp_boundary(&self.composer.draft, self.composer.cursor);
        let goal = self.composer.fields.goal_x;
        let Some((to, x)) = lay.vertical(&self.composer.draft, caret, up, goal, &composer_measure)
        else {
            return false;
        };
        self.edit_draft(|field| field.move_to(to, extend));
        self.composer.fields.goal_x = Some(x);
        true
    }

    /// Plain Up/Down in the composer: move between visual lines; on the first/last line recall
    /// sent prompts (empty draft or an active recall) or jump to the text start/end.
    pub(super) fn composer_arrow(&mut self, up: bool) {
        if self.composer_vertical(up, false) {
            return;
        }
        let draft = self.composer.draft.clone();
        let dir = if up {
            RecallDir::Back
        } else {
            RecallDir::Forward
        };
        if draft.is_empty() || self.composer.fields.recall.is_active(&draft) {
            let prompts = self.prompt_history();
            if let Some(next) = self.composer.fields.recall.step(dir, &prompts, &draft) {
                self.edit_draft(|field| {
                    field.set_text(&next);
                    field.move_doc_end(false);
                    field.clear_history();
                });
                return;
            }
        }
        self.edit_draft(|field| {
            if up {
                field.move_doc_start(false);
            } else {
                field.move_doc_end(false);
            }
        });
    }

    /// Modifier chords for the composer. `true` when consumed.
    pub(crate) fn composer_chord(&mut self, chord: Chord) -> bool {
        let mods = chord.mods;
        let (shift, alt, cmd) = (mods.shift, mods.alt, mods.cmd);
        match chord.key {
            ChordKey::Left | ChordKey::Right => {
                let right = chord.key == ChordKey::Right;
                if cmd {
                    self.composer_line_edge(right, shift);
                } else if alt {
                    self.edit_draft(|field| {
                        if right {
                            field.move_word_right(shift)
                        } else {
                            field.move_word_left(shift)
                        }
                    });
                } else {
                    self.edit_draft(|field| {
                        if right {
                            field.move_right(shift)
                        } else {
                            field.move_left(shift)
                        }
                    });
                }
                true
            }
            ChordKey::Up | ChordKey::Down => {
                let down = chord.key == ChordKey::Down;
                if cmd {
                    self.edit_draft(|field| {
                        if down {
                            field.move_doc_end(shift)
                        } else {
                            field.move_doc_start(shift)
                        }
                    });
                    true
                } else if alt {
                    false
                } else {
                    if !self.composer_vertical(!down, shift) {
                        self.edit_draft(|field| {
                            if down {
                                field.move_doc_end(shift)
                            } else {
                                field.move_doc_start(shift)
                            }
                        });
                    }
                    true
                }
            }
            ChordKey::Home | ChordKey::End => {
                let end = chord.key == ChordKey::End;
                if cmd {
                    self.edit_draft(|field| {
                        if end {
                            field.move_doc_end(shift)
                        } else {
                            field.move_doc_start(shift)
                        }
                    });
                } else {
                    self.composer_line_edge(end, shift);
                }
                true
            }
            ChordKey::Backspace if cmd => {
                let start = self.composer_layout_target(|lay, _, caret| lay.visual_start(caret));
                self.edit_draft(|field| {
                    if start < field.caret() {
                        field.delete_to(start);
                    } else {
                        field.delete_to_line_start();
                    }
                });
                true
            }
            ChordKey::Backspace if alt => {
                self.edit_draft(TextField::delete_word_back);
                true
            }
            ChordKey::Delete if cmd => {
                let end = self.composer_layout_target(|lay, text, caret| {
                    lay.visual_end(text, lay.line_of(caret))
                });
                self.edit_draft(|field| {
                    if end > field.caret() {
                        field.delete_to(end);
                    } else {
                        field.delete_to_line_end();
                    }
                });
                true
            }
            ChordKey::Delete if alt => {
                self.edit_draft(TextField::delete_word_forward);
                true
            }
            ChordKey::Enter if cmd && !shift && !alt => {
                self.submit();
                true
            }
            ChordKey::Enter if alt && !cmd => {
                self.insert_draft("\n");
                true
            }
            _ => false,
        }
    }
}
