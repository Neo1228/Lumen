//! The terminal's search bar: Cmd+F opens it, the query is a shared `TextField`, Enter /
//! Shift+Enter / Cmd+G / `n` / `N` step through the hits, Esc closes it. The hits come from
//! `TerminalSession::find` and are painted by the snapshot overlay.

use std::time::{Duration, Instant};

use lumen_core::textfield::{Lines, TextField};
use lumen_input::KeyInput;
use lumen_terminal::terminal::{FindOptions, TerminalMatch};

use super::view::SearchBarView;
use crate::State;
use crate::status::StatusMessage;

/// Hits are refreshed at most this often while output keeps arriving.
const REFRESH_EVERY: Duration = Duration::from_millis(250);
/// Longest query the field accepts.
const MAX_QUERY_CHARS: usize = 200;

pub(crate) struct TerminalSearch {
    pub(super) open: bool,
    /// The query field has the keyboard; otherwise `n` / `N` step through the hits.
    focused: bool,
    field: TextField,
    pub(super) matches: Vec<TerminalMatch>,
    pub(super) current: Option<usize>,
    /// Rows between the current hit and the newest row; keeps "the same hit" while history grows.
    from_bottom: usize,
    refreshed: Option<Instant>,
    /// Match case / read the query as a regular expression (the bar's toggles).
    options: FindOptions,
    /// The query is a regular expression that does not compile.
    invalid: bool,
}

impl Default for TerminalSearch {
    fn default() -> Self {
        Self {
            open: false,
            focused: false,
            field: TextField::new(Lines::Single).with_limit(MAX_QUERY_CHARS),
            matches: Vec::new(),
            current: None,
            from_bottom: 0,
            refreshed: None,
            options: FindOptions::default(),
            invalid: false,
        }
    }
}

impl TerminalSearch {
    pub(super) fn bar(&self) -> SearchBarView {
        let summary = if self.field.is_empty() {
            String::new()
        } else if self.invalid {
            "Invalid pattern".into()
        } else if self.matches.is_empty() {
            "No matches".into()
        } else {
            let count = if self.matches.len() >= 1_000 {
                "1000+".to_owned()
            } else {
                self.matches.len().to_string()
            };
            match self.current {
                Some(index) => format!("{} of {count}", index + 1),
                None => format!("{count} matches"),
            }
        };
        SearchBarView {
            query: self.field.text().to_owned(),
            caret: self.field.text()[..self.field.caret()].chars().count(),
            focused: self.focused,
            case_sensitive: self.options.case_sensitive,
            regex: self.options.regex,
            summary,
        }
    }
}

impl State {
    /// Cmd+F: show the bar and focus the query (selecting what is in it).
    pub fn terminal_search_open(&mut self) {
        self.sync_terminal_pane();
        let search = &mut self.term.search;
        search.open = true;
        search.focused = true;
        search.field.select_all();
        self.refresh_terminal_search(true);
    }

    /// The bar's `Aa` toggle: match case or not.
    pub fn terminal_search_toggle_case(&mut self) {
        let search = &mut self.term.search;
        search.options.case_sensitive = !search.options.case_sensitive;
        self.refresh_terminal_search(true);
    }

    /// The bar's `.*` toggle: read the query as a regular expression or as plain text.
    pub fn terminal_search_toggle_regex(&mut self) {
        let search = &mut self.term.search;
        search.options.regex = !search.options.regex;
        self.refresh_terminal_search(true);
    }

    pub fn terminal_search_close(&mut self) {
        let search = &mut self.term.search;
        search.open = false;
        search.focused = false;
        search.matches.clear();
        search.current = None;
        self.status = StatusMessage::info("Terminal");
    }

    pub fn terminal_search_query(&self) -> Option<&str> {
        self.term.search.open.then(|| self.term.search.field.text())
    }

    /// Step to the next (`forward`) or previous hit, wrapping, and scroll it into view.
    pub fn terminal_search_step(&mut self, forward: bool) {
        if !self.term.search.open {
            return;
        }
        self.refresh_terminal_search(false);
        let count = self.term.search.matches.len();
        if count == 0 {
            return;
        }
        let next = match (self.term.search.current, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(index), true) => (index + 1) % count,
            (Some(index), false) => (index + count - 1) % count,
        };
        self.select_terminal_match(next);
    }

    fn select_terminal_match(&mut self, index: usize) {
        let Some(line) = self.term.search.matches.get(index).map(|hit| hit.line) else {
            return;
        };
        self.term.search.current = Some(index);
        if let Some(session) = self.term.session.as_mut() {
            session.reveal_line(line);
            let total = session.history_len() + usize::from(session.rows());
            self.term.search.from_bottom = total.saturating_sub(line);
        }
    }

    /// Re-run the search against the current scrollback. `jump` moves to the first hit at or
    /// after the view (a query edit); otherwise the current hit keeps its place.
    pub(super) fn refresh_terminal_search(&mut self, jump: bool) {
        if !self.term.search.open {
            return;
        }
        let Some(session) = self.term.session.as_ref() else {
            return;
        };
        let query = self.term.search.field.text().to_owned();
        let (matches, invalid) = match session.find_with(&query, self.term.search.options) {
            Ok(matches) => (matches, false),
            Err(_) => (Vec::new(), true),
        };
        let total = session.history_len() + usize::from(session.rows());
        let search = &mut self.term.search;
        search.refreshed = Some(Instant::now());
        search.invalid = invalid;
        search.current = if jump {
            None
        } else {
            search.current.and_then(|_| {
                // Same hit as before: the one nearest to its old distance from the bottom.
                matches
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, hit)| {
                        total.saturating_sub(hit.line).abs_diff(search.from_bottom)
                    })
                    .map(|(index, _)| index)
            })
        };
        search.matches = matches;
        if jump && !search.matches.is_empty() {
            // The first hit on or below the top of the view, else the last one.
            let top_line = session.history_len().saturating_sub(session.view_offset());
            let index = search
                .matches
                .iter()
                .position(|hit| hit.line >= top_line)
                .unwrap_or(search.matches.len() - 1);
            self.select_terminal_match(index);
        }
    }

    /// Called from the poll loop: new output may have moved or added hits.
    pub(super) fn refresh_search_on_output(&mut self) {
        let due = self
            .term
            .search
            .refreshed
            .is_none_or(|at| at.elapsed() >= REFRESH_EVERY);
        if self.term.search.open && due && !self.term.search.field.is_empty() {
            self.refresh_terminal_search(false);
        }
    }

    /// Keys while the bar is open. `true` when consumed.
    pub(crate) fn terminal_search_key(&mut self, key: &KeyInput) -> bool {
        if !self.term.search.open {
            return false;
        }
        if matches!(key, KeyInput::Escape) {
            self.terminal_search_close();
            return true;
        }
        let focused = self.term.search.focused;
        let edited = match key {
            KeyInput::Enter | KeyInput::Down if focused => {
                // Enter commits the query: step to the next hit and hand `n` / `N` the keys.
                self.term.search.focused = false;
                self.terminal_search_step(true);
                return true;
            }
            KeyInput::Newline | KeyInput::Up if focused => {
                self.term.search.focused = false;
                self.terminal_search_step(false);
                return true;
            }
            KeyInput::Enter | KeyInput::Down => {
                self.terminal_search_step(true);
                return true;
            }
            KeyInput::Newline | KeyInput::Up => {
                self.terminal_search_step(false);
                return true;
            }
            KeyInput::Text(text) if !focused => match text.as_str() {
                "n" => {
                    self.terminal_search_step(true);
                    return true;
                }
                "N" => {
                    self.terminal_search_step(false);
                    return true;
                }
                "/" | "i" => {
                    self.term.search.focused = true;
                    return true;
                }
                _ => return true,
            },
            KeyInput::Text(text) => {
                let single_line: String = text.chars().filter(|ch| !ch.is_control()).collect();
                self.term.search.field.insert(&single_line)
            }
            KeyInput::Backspace if focused => self.term.search.field.backspace(),
            KeyInput::Delete if focused => self.term.search.field.delete_forward(),
            KeyInput::Left if focused => {
                self.term.search.field.move_left(false);
                false
            }
            KeyInput::Right if focused => {
                self.term.search.field.move_right(false);
                false
            }
            KeyInput::Home if focused => {
                self.term.search.field.move_line_start(false);
                false
            }
            KeyInput::End if focused => {
                self.term.search.field.move_line_end(false);
                false
            }
            KeyInput::SelectAll if focused => {
                self.term.search.field.select_all();
                false
            }
            KeyInput::Paste | KeyInput::Copy | KeyInput::Cut => return true,
            // Everything else (app shortcuts, Cmd+C on a selection, ...) keeps its meaning.
            _ => return false,
        };
        if edited {
            self.refresh_terminal_search(true);
        }
        true
    }
}
