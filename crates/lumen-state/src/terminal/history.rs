//! Command history picker: the finished commands of this session from OSC 133 `B`..`C`
//! marks, newest first, filtered by a fuzzy-free query field. `Cmd+R` (macOS) or
//! `Ctrl+Shift+R` opens it; typing filters, Up/Down select, Enter pastes and runs the
//! command, Escape closes.

use std::collections::HashSet;

use lumen_core::textfield::{Lines, TextField};
use lumen_input::KeyInput;
use lumen_terminal::terminal::TerminalSession;

use super::view::HistoryPickerView;
use crate::State;
use crate::status::StatusMessage;

/// Longest query the field accepts.
const MAX_QUERY_CHARS: usize = 200;
/// Rows the picker paints at once; the selected row stays inside the window.
const VISIBLE_ROWS: usize = 8;

pub(crate) struct TerminalHistoryPicker {
    pub(super) open: bool,
    field: TextField,
    /// All commands of the session, newest first and deduplicated.
    commands: Vec<String>,
    /// Selected index in the filtered list.
    selected: usize,
}

impl Default for TerminalHistoryPicker {
    fn default() -> Self {
        Self {
            open: false,
            field: TextField::new(Lines::Single).with_limit(MAX_QUERY_CHARS),
            commands: Vec::new(),
            selected: 0,
        }
    }
}

impl TerminalHistoryPicker {
    /// Commands matching the query, newest first.
    pub(super) fn filtered(&self) -> Vec<String> {
        let query = self.field.text().trim().to_lowercase();
        self.commands
            .iter()
            .filter(|command| query.is_empty() || command.to_lowercase().contains(&query))
            .cloned()
            .collect()
    }

    pub(super) fn view(&self) -> Option<HistoryPickerView> {
        if !self.open {
            return None;
        }
        let filtered = self.filtered();
        let total = filtered.len();
        let selected = self.selected.min(total.saturating_sub(1));
        let start = selected
            .saturating_add(1)
            .saturating_sub(VISIBLE_ROWS)
            .min(total.saturating_sub(VISIBLE_ROWS));
        let rows = filtered
            .into_iter()
            .skip(start)
            .take(VISIBLE_ROWS)
            .collect();
        Some(HistoryPickerView {
            query: self.field.text().to_owned(),
            caret: self.field.text()[..self.field.caret()].chars().count(),
            selected: selected.saturating_sub(start),
            rows,
            total,
        })
    }
}

impl State {
    /// Open the command history picker with every finished command of this session.
    pub fn terminal_history_open(&mut self) {
        self.sync_terminal_pane();
        let Some(session) = self.terms.term.session.as_ref() else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.no_terminal_is_running"));
            return;
        };
        // Newest first, one entry per distinct command line.
        let mut seen = HashSet::new();
        let mut commands = Vec::new();
        for command in session.command_history().into_iter().rev() {
            if seen.insert(command.clone()) {
                commands.push(command);
            }
        }
        self.terms.term.search.open = false;
        self.terms.term.paste_prompt = None;
        let picker = TerminalHistoryPicker {
            open: true,
            commands,
            ..Default::default()
        };
        self.terms.term.history = picker;
        self.terms.term.history.open = true;
    }

    pub fn terminal_history_close(&mut self) {
        self.terms.term.history = TerminalHistoryPicker::default();
    }

    /// The picker overlay for the view.
    pub(super) fn terminal_history_view(&self) -> Option<HistoryPickerView> {
        self.terms.term.history.view()
    }

    /// Keys while the history picker is open. `true` when consumed.
    pub(crate) fn terminal_history_key(&mut self, key: &KeyInput) -> bool {
        if !self.terms.term.history.open {
            return false;
        }
        match key {
            KeyInput::Escape => {
                self.terminal_history_close();
                true
            }
            KeyInput::Enter => {
                let selected = self
                    .terms
                    .term
                    .history
                    .filtered()
                    .get(self.terms.term.history.selected)
                    .cloned();
                self.terminal_history_close();
                if let Some(command) = selected {
                    self.terminal_run_history_command(&command);
                }
                true
            }
            KeyInput::Up => {
                let total = self.terms.term.history.filtered().len();
                if total > 0 {
                    let selected = self.terms.term.history.selected.min(total - 1);
                    self.terms.term.history.selected = (selected + total - 1) % total;
                }
                true
            }
            KeyInput::Down => {
                let total = self.terms.term.history.filtered().len();
                if total > 0 {
                    let selected = self.terms.term.history.selected.min(total - 1);
                    self.terms.term.history.selected = (selected + 1) % total;
                }
                true
            }
            KeyInput::Text(text) => {
                let single_line: String = text.chars().filter(|ch| !ch.is_control()).collect();
                self.terms.term.history.field.insert(&single_line);
                self.terms.term.history.selected = 0;
                true
            }
            KeyInput::Backspace => {
                self.terms.term.history.field.backspace();
                self.terms.term.history.selected = 0;
                true
            }
            KeyInput::Delete => {
                self.terms.term.history.field.delete_forward();
                self.terms.term.history.selected = 0;
                true
            }
            KeyInput::Left => {
                self.terms.term.history.field.move_left(false);
                true
            }
            KeyInput::Right => {
                self.terms.term.history.field.move_right(false);
                true
            }
            KeyInput::Home => {
                self.terms.term.history.field.move_line_start(false);
                true
            }
            KeyInput::End => {
                self.terms.term.history.field.move_line_end(false);
                true
            }
            KeyInput::SelectAll => {
                self.terms.term.history.field.select_all();
                true
            }
            _ => true,
        }
    }

    /// Paste a picked command at the prompt and run it (through broadcast when active).
    fn terminal_run_history_command(&mut self, command: &str) {
        let live = self
            .terms
            .term
            .session
            .as_ref()
            .is_some_and(|session: &TerminalSession| !session.exited);
        if !live {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.terminal_exited_press_enter_to_restart",
            ));
            return;
        }
        self.terminal_paste_now(command);
        self.terminal_send(b"\r");
        self.terms.term.dirty = true;
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "state.msg.ran_history_command_arg0",
            &[(
                "arg0",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(
                    &(crate::util::shorten(command, 60)),
                )),
            )],
        ));
    }
}
