//! Inline terminal title rename: the toolbar title becomes a field while renaming.

use lumen_core::textfield::{Lines, TextField};
use lumen_input::KeyInput;

use crate::State;

use super::actions::MAX_TITLE_CHARS;
use super::view::RenameView;

/// Renaming state of the active terminal tab.
#[derive(Default)]
pub(crate) struct TerminalRename {
    pub(super) open: bool,
    field: TextField,
}

impl TerminalRename {
    pub(super) fn view(&self) -> Option<RenameView> {
        self.open.then(|| RenameView {
            text: self.field.text().to_owned(),
            caret: self.field.text()[..self.field.caret()].chars().count(),
        })
    }

    pub(super) fn reset(&mut self) {
        self.open = false;
        self.field = TextField::new(Lines::Single).with_limit(MAX_TITLE_CHARS);
    }
}

impl State {
    /// Begin renaming the active terminal tab inline (context menu **Set title…**).
    pub fn terminal_rename_open(&mut self) {
        self.sync_terminal_pane();
        self.focus_terminal();
        let current = self.terms.term.title.clone().unwrap_or_default();
        self.terms.term.rename.open = true;
        self.terms.term.rename.field = TextField::new(Lines::Single).with_limit(MAX_TITLE_CHARS);
        self.terms.term.rename.field.set_text(
            current
                .chars()
                .take(MAX_TITLE_CHARS)
                .collect::<String>()
                .as_str(),
        );
        self.terms.term.rename.field.select_all();
    }

    pub fn terminal_rename_cancel(&mut self) {
        self.terms.term.rename.reset();
    }

    /// Apply the typed title and close the field.
    pub fn terminal_rename_commit(&mut self) {
        let title = self.terms.term.rename.field.text().to_owned();
        self.terms.term.rename.reset();
        self.terminal_set_title(&title);
    }

    /// Keys while the rename field is open. True when consumed.
    pub(crate) fn terminal_rename_key(&mut self, key: &KeyInput) -> bool {
        if !self.terms.term.rename.open {
            return false;
        }
        if matches!(key, KeyInput::Enter) {
            self.terminal_rename_commit();
            return true;
        }
        if matches!(key, KeyInput::Escape) {
            self.terminal_rename_cancel();
            return true;
        }
        let rename = &mut self.terms.term.rename;
        let edited = match key {
            KeyInput::Text(text) => {
                let single_line: String = text.chars().filter(|ch| !ch.is_control()).collect();
                rename.field.insert(&single_line)
            }
            KeyInput::Backspace => rename.field.backspace(),
            KeyInput::Delete => rename.field.delete_forward(),
            KeyInput::Left => {
                rename.field.move_left(false);
                false
            }
            KeyInput::Right => {
                rename.field.move_right(false);
                false
            }
            KeyInput::Home => {
                rename.field.move_line_start(false);
                false
            }
            KeyInput::End => {
                rename.field.move_line_end(false);
                false
            }
            KeyInput::SelectAll => {
                rename.field.select_all();
                false
            }
            KeyInput::Paste | KeyInput::Copy | KeyInput::Cut => return true,
            _ => return false,
        };
        let _ = edited;
        true
    }
}
