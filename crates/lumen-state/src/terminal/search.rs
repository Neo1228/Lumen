//! The terminal's search bar: Cmd+F opens it, the query is a shared `TextField`, Enter /
//! Shift+Enter / Cmd+G / `n` / `N` step through the hits, Esc closes it. The hits come from
//! `TerminalSession::find` and are painted by the snapshot overlay. The **All tabs** toggle
//! extends the query to every terminal tab in the pane, switching tabs as the selection
//! crosses into another tab's hits.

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
/// Cap on hits collected across every tab in the pane.
const MAX_ALL_HITS: usize = 5_000;

/// One hit with the strip index of the tab it belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SearchHit {
    pub tab: usize,
    pub hit: TerminalMatch,
}

pub(crate) struct TerminalSearch {
    pub(super) open: bool,
    /// The query field has the keyboard; otherwise `n` / `N` step through the hits.
    focused: bool,
    field: TextField,
    /// Hits of the active tab (painted by the snapshot overlay).
    pub(super) matches: Vec<TerminalMatch>,
    /// Index into `matches` of the hit on screen.
    pub(super) current: Option<usize>,
    /// Search every terminal tab in the pane and aggregate the hit count.
    all_tabs: bool,
    /// Hits of every terminal tab, oldest tab first.
    all_hits: Vec<SearchHit>,
    /// Index into `all_hits` of the current hit while `all_tabs` is on.
    all_current: Option<usize>,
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
            all_tabs: false,
            all_hits: Vec::new(),
            all_current: None,
            from_bottom: 0,
            refreshed: None,
            options: FindOptions::default(),
            invalid: false,
        }
    }
}

impl TerminalSearch {
    pub(super) fn bar(&self) -> SearchBarView {
        let (total, current) = if self.all_tabs {
            (self.all_hits.len(), self.all_current)
        } else {
            (self.matches.len(), self.current)
        };
        let summary = if self.field.is_empty() {
            "0/0".to_owned()
        } else if self.invalid {
            lumen_i18n::tr("terminal_browser.search.invalid")
        } else if total == 0 {
            lumen_i18n::tr("terminal_browser.search.no_results")
        } else {
            let cap = if self.all_tabs { MAX_ALL_HITS } else { 1_000 };
            let capped = total >= cap;
            let count = if capped {
                format!("{cap}+")
            } else {
                total.to_string()
            };
            match current {
                Some(index) => format!("{}/{count}", index + 1),
                None if capped => count,
                None => format!("{count}+"),
            }
        };
        SearchBarView {
            query: self.field.text().to_owned(),
            caret: self.field.text()[..self.field.caret()].chars().count(),
            focused: self.focused,
            case_sensitive: self.options.case_sensitive,
            regex: self.options.regex,
            all_tabs: self.all_tabs,
            summary,
        }
    }
}

impl State {
    /// Cmd+F: show the bar and focus the query (selecting what is in it).
    pub fn terminal_search_open(&mut self) {
        self.sync_terminal_pane();
        self.terms.term.history = Default::default();
        let search = &mut self.terms.term.search;
        search.open = true;
        search.focused = true;
        search.field.select_all();
        self.refresh_terminal_search(true);
    }

    /// The bar's `Aa` toggle: match case or not.
    pub fn terminal_search_toggle_case(&mut self) {
        let search = &mut self.terms.term.search;
        search.options.case_sensitive = !search.options.case_sensitive;
        self.refresh_terminal_search(true);
    }

    /// The bar's `.*` toggle: read the query as a regular expression or as plain text.
    pub fn terminal_search_toggle_regex(&mut self) {
        let search = &mut self.terms.term.search;
        search.options.regex = !search.options.regex;
        self.refresh_terminal_search(true);
    }

    /// The bar's **All tabs** toggle: search every terminal tab in the pane.
    pub fn terminal_search_toggle_all_tabs(&mut self) {
        self.sync_terminal_pane();
        let search = &mut self.terms.term.search;
        search.all_tabs = !search.all_tabs;
        self.refresh_terminal_search(true);
    }

    pub fn terminal_search_close(&mut self) {
        let search = &mut self.terms.term.search;
        search.open = false;
        search.focused = false;
        search.matches.clear();
        search.current = None;
        search.all_hits.clear();
        search.all_current = None;
        self.status = StatusMessage::info(lumen_i18n::tr("terminal.title"));
    }

    pub fn terminal_search_query(&self) -> Option<&str> {
        self.terms
            .term
            .search
            .open
            .then(|| self.terms.term.search.field.text())
    }

    /// Step to the next (`forward`) or previous hit, wrapping, and scroll it into view.
    pub fn terminal_search_step(&mut self, forward: bool) {
        if !self.terms.term.search.open {
            return;
        }
        self.refresh_terminal_search(false);
        if self.terms.term.search.all_tabs {
            let count = self.terms.term.search.all_hits.len();
            if count == 0 {
                return;
            }
            let next = match (self.terms.term.search.all_current, forward) {
                (None, true) => 0,
                (None, false) => count - 1,
                (Some(index), true) => (index + 1) % count,
                (Some(index), false) => (index + count - 1) % count,
            };
            self.select_all_hit(next);
            return;
        }
        let count = self.terms.term.search.matches.len();
        if count == 0 {
            return;
        }
        let next = match (self.terms.term.search.current, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(index), true) => (index + 1) % count,
            (Some(index), false) => (index + count - 1) % count,
        };
        self.select_terminal_match(next);
    }

    fn select_terminal_match(&mut self, index: usize) {
        let Some(line) = self
            .terms
            .term
            .search
            .matches
            .get(index)
            .map(|hit| hit.line)
        else {
            return;
        };
        self.terms.term.search.current = Some(index);
        if let Some(session) = self.terms.term.session.as_mut() {
            session.reveal_line(line);
            let total = session.history_len() + usize::from(session.rows());
            self.terms.term.search.from_bottom = total.saturating_sub(line);
        }
    }

    /// Make all-tabs hit `index` current, switching tabs when the hit lives in another tab.
    fn select_all_hit(&mut self, index: usize) {
        let Some(chosen) = self.terms.term.search.all_hits.get(index).cloned() else {
            return;
        };
        let active = self.terms.term.active_tab_index();
        if chosen.tab != active {
            self.terminal_select_tab_keep_search(chosen.tab);
        }
        let matches: Vec<TerminalMatch> = self
            .terms
            .term
            .search
            .all_hits
            .iter()
            .filter(|entry| entry.tab == chosen.tab)
            .map(|entry| entry.hit.clone())
            .collect();
        let local = matches.iter().position(|hit| {
            hit.line == chosen.hit.line
                && hit.start_col == chosen.hit.start_col
                && hit.end_col == chosen.hit.end_col
        });
        let search = &mut self.terms.term.search;
        search.matches = matches;
        search.all_current = Some(index);
        search.current = local;
        if let Some(session) = self.terms.term.session.as_mut() {
            session.reveal_line(chosen.hit.line);
            let total = session.history_len() + usize::from(session.rows());
            search.from_bottom = total.saturating_sub(chosen.hit.line);
        }
    }

    /// Re-run the search against the current scrollback. `jump` moves to the first hit at or
    /// after the view (a query edit); otherwise the current hit keeps its place.
    pub(super) fn refresh_terminal_search(&mut self, jump: bool) {
        self.refresh_terminal_search_select(jump, None);
    }

    /// [`Self::refresh_terminal_search`] with an explicit all-tabs hit to keep selected.
    #[allow(
        clippy::too_many_lines,
        reason = "one search refresh flow: active tab, all-tabs aggregate and hit selection share state"
    )]
    fn refresh_terminal_search_select(&mut self, jump: bool, select_all: Option<usize>) {
        if !self.terms.term.search.open {
            return;
        }
        let query = self.terms.term.search.field.text().to_owned();
        let options = self.terms.term.search.options;
        let all_tabs = self.terms.term.search.all_tabs;
        let active_idx = self.terms.term.active_tab_index();
        let (active_matches, mut invalid) = match self.terms.term.session.as_ref() {
            Some(session) => match session.find_with(&query, options) {
                Ok(matches) => (matches, false),
                Err(_) => (Vec::new(), true),
            },
            None => (Vec::new(), false),
        };
        let mut all_hits = Vec::new();
        if all_tabs && !query.is_empty() && !invalid {
            (all_hits, invalid) = self.all_tab_hits(&query, options, &active_matches);
        }
        let total_rows = self.terms.term.session.as_ref().map_or(0, |session| {
            session.history_len() + usize::from(session.rows())
        });
        let top_line = self.terms.term.session.as_ref().map_or(0, |session| {
            session.history_len().saturating_sub(session.view_offset())
        });
        let old_hit = self
            .terms
            .term
            .search
            .all_current
            .and_then(|index| self.terms.term.search.all_hits.get(index).cloned());
        let old_from_bottom = self.terms.term.search.from_bottom;
        let old_current = self.terms.term.search.current;

        let mut chosen_all: Option<usize> = None;
        let mut active_choice: Option<usize> = None;
        if all_tabs {
            if invalid || all_hits.is_empty() {
                chosen_all = None;
            } else if let Some(index) = select_all {
                chosen_all = Some(index.min(all_hits.len() - 1));
            } else if jump {
                let active_options: Vec<(usize, usize)> = all_hits
                    .iter()
                    .enumerate()
                    .filter(|(_, entry)| entry.tab == active_idx)
                    .map(|(index, entry)| (index, entry.hit.line))
                    .collect();
                let active_pick = active_options
                    .iter()
                    .find(|(_, line)| *line >= top_line)
                    .or_else(|| active_options.last())
                    .map(|(index, _)| *index);
                chosen_all = active_pick.or(Some(0));
            } else if let Some(old) = old_hit.as_ref() {
                chosen_all = all_hits
                    .iter()
                    .position(|entry| {
                        entry.tab == old.tab
                            && entry.hit.line == old.hit.line
                            && entry.hit.start_col == old.hit.start_col
                            && entry.hit.end_col == old.hit.end_col
                    })
                    .or_else(|| {
                        all_hits
                            .iter()
                            .enumerate()
                            .min_by_key(|(_, entry)| {
                                total_rows
                                    .saturating_sub(entry.hit.line)
                                    .abs_diff(old_from_bottom)
                            })
                            .map(|(index, _)| index)
                    });
            } else {
                chosen_all = None;
            }
        }
        if chosen_all.is_none() && !all_tabs && !invalid {
            if jump {
                active_choice = active_matches
                    .iter()
                    .position(|hit| hit.line >= top_line)
                    .or_else(|| active_matches.len().checked_sub(1));
            } else {
                active_choice = old_current
                    .filter(|index| *index < active_matches.len())
                    .or_else(|| {
                        active_matches
                            .iter()
                            .enumerate()
                            .min_by_key(|(_, hit)| {
                                total_rows
                                    .saturating_sub(hit.line)
                                    .abs_diff(old_from_bottom)
                            })
                            .map(|(index, _)| index)
                    });
            }
        }

        // Switching tabs during a jump or explicit selection keeps the search open.
        let mut switched = false;
        if let Some(chosen) = chosen_all.and_then(|index| all_hits.get(index))
            && chosen.tab != active_idx
        {
            self.terminal_select_tab_keep_search(chosen.tab);
            switched = true;
        }

        let matches_for_active = if all_tabs && chosen_all.is_some() {
            let target_tab = chosen_all
                .and_then(|index| all_hits.get(index))
                .map_or(active_idx, |entry| entry.tab);
            if switched || target_tab != active_idx {
                all_hits
                    .iter()
                    .filter(|entry| entry.tab == target_tab)
                    .map(|entry| entry.hit.clone())
                    .collect()
            } else {
                active_matches
            }
        } else if all_tabs && switched {
            let active_now = self.terms.term.active_tab_index();
            all_hits
                .iter()
                .filter(|entry| entry.tab == active_now)
                .map(|entry| entry.hit.clone())
                .collect()
        } else {
            active_matches
        };
        let chosen_hit = chosen_all.and_then(|index| all_hits.get(index).cloned());
        let local_current = if all_tabs {
            chosen_hit.as_ref().and_then(|chosen| {
                (chosen.tab == self.terms.term.active_tab_index()).then(|| {
                    matches_for_active.iter().position(|hit| {
                        hit.line == chosen.hit.line
                            && hit.start_col == chosen.hit.start_col
                            && hit.end_col == chosen.hit.end_col
                    })
                })?
            })
        } else {
            active_choice
        };

        let search = &mut self.terms.term.search;
        search.refreshed = Some(Instant::now());
        search.invalid = invalid;
        search.matches = matches_for_active;
        search.current = local_current;
        search.all_hits = all_hits;
        search.all_current = chosen_all;
        if jump || select_all.is_some() {
            self.reveal_search_hit(chosen_hit, local_current);
        }
    }

    /// Scroll to the chosen hit and remember how far it is from the bottom.
    fn reveal_search_hit(&mut self, chosen_hit: Option<SearchHit>, local_current: Option<usize>) {
        let search = &mut self.terms.term.search;
        if let Some(hit) = chosen_hit {
            if let Some(session) = self.terms.term.session.as_mut() {
                session.reveal_line(hit.hit.line);
                let total = session.history_len() + usize::from(session.rows());
                search.from_bottom = total.saturating_sub(hit.hit.line);
            }
        } else if let Some(index) = local_current
            && let Some(line) = search.matches.get(index).map(|hit| hit.line)
            && let Some(session) = self.terms.term.session.as_mut()
        {
            session.reveal_line(line);
            let total = session.history_len() + usize::from(session.rows());
            search.from_bottom = total.saturating_sub(line);
        }
    }

    /// The hits of every tab's scrollback, and whether the query failed to compile.
    fn all_tab_hits(
        &self,
        query: &str,
        options: FindOptions,
        active_matches: &[TerminalMatch],
    ) -> (Vec<SearchHit>, bool) {
        let active_idx = self.terms.term.active_tab_index();
        let tab_total = self.terms.term.tab_count();
        let mut invalid = false;
        let mut all_hits = Vec::new();
        if !query.is_empty() {
            for strip in 0..tab_total {
                let hits = if strip == active_idx {
                    active_matches.to_vec()
                } else {
                    let stash = if strip < active_idx { strip } else { strip - 1 };
                    let Some(session) = self
                        .terms
                        .term
                        .tabs
                        .get(stash)
                        .and_then(|tab| tab.session.as_ref())
                    else {
                        continue;
                    };
                    match session.find_with(query, options) {
                        Ok(hits) => hits,
                        Err(_) => {
                            invalid = true;
                            break;
                        }
                    }
                };
                for hit in hits {
                    all_hits.push(SearchHit { tab: strip, hit });
                    if all_hits.len() >= MAX_ALL_HITS {
                        break;
                    }
                }
                if all_hits.len() >= MAX_ALL_HITS {
                    break;
                }
            }
            if invalid {
                all_hits.clear();
            }
        }
        (all_hits, invalid)
    }

    /// Called from the poll loop: new output may have moved or added hits.
    pub(super) fn refresh_search_on_output(&mut self) {
        let due = self
            .terms
            .term
            .search
            .refreshed
            .is_none_or(|at| at.elapsed() >= REFRESH_EVERY);
        if self.terms.term.search.open && due && !self.terms.term.search.field.is_empty() {
            self.refresh_terminal_search(false);
        }
    }

    /// Keys while the bar is open. `true` when consumed.
    pub(crate) fn terminal_search_key(&mut self, key: &KeyInput) -> bool {
        if !self.terms.term.search.open {
            return false;
        }
        if matches!(key, KeyInput::Escape) {
            self.terminal_search_close();
            return true;
        }
        let focused = self.terms.term.search.focused;
        let edited = match key {
            KeyInput::Enter | KeyInput::Down if focused => {
                // Enter commits the query: step to the next hit and hand `n` / `N` the keys.
                self.terms.term.search.focused = false;
                self.terminal_search_step(true);
                return true;
            }
            KeyInput::Newline | KeyInput::Up if focused => {
                self.terms.term.search.focused = false;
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
                    self.terms.term.search.focused = true;
                    return true;
                }
                _ => return true,
            },
            KeyInput::Text(text) => {
                let single_line: String = text.chars().filter(|ch| !ch.is_control()).collect();
                self.terms.term.search.field.insert(&single_line)
            }
            KeyInput::Backspace if focused => self.terms.term.search.field.backspace(),
            KeyInput::Delete if focused => self.terms.term.search.field.delete_forward(),
            KeyInput::Left if focused => {
                self.terms.term.search.field.move_left(false);
                false
            }
            KeyInput::Right if focused => {
                self.terms.term.search.field.move_right(false);
                false
            }
            KeyInput::Home if focused => {
                self.terms.term.search.field.move_line_start(false);
                false
            }
            KeyInput::End if focused => {
                self.terms.term.search.field.move_line_end(false);
                false
            }
            KeyInput::SelectAll if focused => {
                self.terms.term.search.field.select_all();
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
