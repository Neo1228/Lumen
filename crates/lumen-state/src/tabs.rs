//! Center-tab model glue: tab ids, open/close/cycle.

use lumen_core::dock::{PRIMARY_GROUP, SplitDock};
use lumen_core::tabs::{TabKind, TabModel};

use crate::INBOX_TAB;
use crate::PULL_REQUEST_TAB;
use crate::SETTINGS_TAB;
use crate::State;
use crate::TASKS_TAB;
use crate::model::NEW_SESSION_TITLE;
use crate::types::{CenterTab, FocusArea};

pub(super) const TERMINAL_TAB: &str = "__terminal__";

/// Map a tab id (session id or one of the special tab ids) to its tab kind.
fn tab_kind_from_id(id: &str) -> TabKind {
    match id {
        SETTINGS_TAB => TabKind::Settings,
        INBOX_TAB => TabKind::Inbox,
        TERMINAL_TAB => TabKind::Terminal,
        TASKS_TAB => TabKind::Tasks,
        PULL_REQUEST_TAB => TabKind::PullRequest,
        other => TabKind::Session(other.to_owned()),
    }
}

pub(super) fn tab_id_from_kind(kind: &TabKind) -> String {
    match kind {
        TabKind::Settings => SETTINGS_TAB.to_owned(),
        TabKind::Inbox => INBOX_TAB.to_owned(),
        TabKind::Terminal => TERMINAL_TAB.to_owned(),
        TabKind::Tasks => TASKS_TAB.to_owned(),
        TabKind::PullRequest => PULL_REQUEST_TAB.to_owned(),
        TabKind::Session(id) => id.clone(),
    }
}

fn tab_kind_from_key(key: &str) -> Option<TabKind> {
    match key {
        "tab.settings" => Some(TabKind::Settings),
        "tab.inbox" => Some(TabKind::Inbox),
        "tab.terminal" => Some(TabKind::Terminal),
        "tab.tasks" => Some(TabKind::Tasks),
        "tab.pull_request" => Some(TabKind::PullRequest),
        other => other
            .strip_prefix("tab.session.")
            .filter(|id| !id.is_empty())
            .map(|id| TabKind::Session(id.to_owned())),
    }
}

pub(super) fn group_from_dock_key(key: &str) -> Option<u32> {
    let rest = key.strip_prefix("dock.")?;
    let (group, _) = rest.split_once('.')?;
    group.parse::<u32>().ok()
}

pub(super) fn parse_dock_tab_key(key: &str) -> Option<(u32, TabKind)> {
    if let Some(rest) = key.strip_prefix("dock.") {
        let (group, tab_key) = rest.split_once('.')?;
        let group = group.parse::<u32>().ok()?;
        let tab = tab_kind_from_key(tab_key)?;
        Some((group, tab))
    } else {
        tab_kind_from_key(key).map(|tab| (PRIMARY_GROUP, tab))
    }
}

impl State {
    // ---- the workbench, read ----

    /// The primary tab strip (the centre pane's tabs).
    pub fn tabs(&self) -> &TabModel {
        self.bench.primary()
    }

    /// The split layout and its non-primary panes.
    pub fn dock(&self) -> &SplitDock {
        self.bench.dock()
    }

    /// What the centre pane shows: derived from the primary strip's active tab, never stored.
    pub(crate) fn center_tab(&self) -> CenterTab {
        match self.bench.center() {
            TabKind::Settings => CenterTab::Settings,
            TabKind::Inbox => CenterTab::Inbox,
            TabKind::Terminal => CenterTab::Terminal,
            TabKind::Tasks => CenterTab::Tasks,
            TabKind::PullRequest => CenterTab::PullRequest,
            TabKind::Session(_) => CenterTab::Chat,
        }
    }

    /// Where keyboard input goes.
    pub(crate) fn focus(&self) -> FocusArea {
        self.bench.area()
    }

    /// Move input focus (terminal focus without a visible terminal falls back to the chat).
    pub(crate) fn set_focus(&mut self, area: FocusArea) {
        self.bench.set_area(area);
    }

    pub(crate) fn focused_group(&self) -> u32 {
        self.bench.focused_group()
    }

    // ---- keeping the rest of the state in step with the workbench ----

    /// Make the workbench agree with the sessions: tabs of deleted sessions go, the active
    /// session has a tab, and a chat centre shows the active session.
    pub(super) fn sync_open_tabs(&mut self) {
        let valid: Vec<String> = self
            .sessions
            .iter()
            .map(|session| session.id.clone())
            .collect();
        self.bench.sync_sessions(&valid);
        let active_id = self
            .active_session()
            .map(|session| session.id.clone())
            .filter(|id| !id.is_empty());
        if let Some(id) = active_id {
            self.bench.ensure_session(&id);
            if matches!(self.bench.center(), TabKind::Session(_)) {
                self.bench.show_in_primary(TabKind::Session(id));
            }
        }
    }

    /// After the centre tab changed: spawn the terminal a terminal tab needs, point the active
    /// session at a session tab, or repair a session tab whose session is gone.
    pub(super) fn apply_active_tab(&mut self) {
        match self.bench.center().clone() {
            TabKind::Settings | TabKind::Inbox | TabKind::Tasks | TabKind::PullRequest => {}
            TabKind::Terminal => {
                if self.term.session.is_none() {
                    self.open_terminal();
                }
            }
            TabKind::Session(id) => {
                if let Some(index) = self.sessions.iter().position(|session| session.id == id) {
                    let left = self.active_session().map(|session| session.id.clone());
                    self.note_session_left(left, &id);
                    self.active = index;
                    self.scroll_up = 0.0;
                    self.chat_scroll_extra.set(0.0);
                } else {
                    let active_id = self
                        .active_session()
                        .map(|session| session.id.clone())
                        .unwrap_or_default();
                    if active_id.is_empty() {
                        self.new_session();
                    } else {
                        self.bench.show_in_primary(TabKind::Session(active_id));
                    }
                }
            }
        }
    }

    pub fn select_tab_kind(&mut self, kind: TabKind) {
        match &kind {
            TabKind::Settings => self.show_settings(),
            TabKind::Inbox => self.open_inbox(),
            TabKind::Tasks => self.open_tasks(),
            TabKind::PullRequest => {
                self.open_forge_page(TabKind::PullRequest);
                self.reload_forge_pr();
            }
            TabKind::Terminal => {
                self.exit_edit_mode();
                self.bench.show_in_primary(TabKind::Terminal);
                if self.term.session.is_none() {
                    self.open_terminal();
                }
                self.save();
            }
            TabKind::Session(id) => {
                if let Some(index) = self.sessions.iter().position(|session| &session.id == id) {
                    self.select_session(index);
                    self.save();
                }
            }
        }
    }

    pub fn cycle_tab(&mut self, delta: i32) {
        let len = self.tabs().tabs.len();
        if len <= 1 {
            return;
        }
        let Some(current) = self
            .tabs()
            .tabs
            .iter()
            .position(|tab| *tab == self.tabs().active)
        else {
            return;
        };
        let next = ((current as i32 + delta).rem_euclid(len as i32)) as usize;
        if let Some(kind) = self.tabs().tabs.get(next).cloned() {
            self.select_tab_kind(kind);
        }
    }

    pub fn close_tab(&mut self, id: &str) {
        let kind = tab_kind_from_id(id);
        if kind == TabKind::Terminal && self.terminal_close_needs_confirm() {
            return;
        }
        let closed = self.bench.close(&kind);
        if closed.removed {
            self.note_tab_closed(kind.clone());
        }
        if closed.primary_emptied {
            if matches!(kind, TabKind::Session(_)) {
                self.reopen_after_last_tab_closed();
            } else {
                self.select_center_chat();
            }
        } else if closed.primary_changed {
            self.apply_active_tab();
            self.sync_open_tabs();
        } else if !closed.removed && !matches!(kind, TabKind::Session(_)) {
            // Closing a special tab that is not open lands on the chat, as it always did.
            self.select_center_chat();
        } else {
            self.sync_open_tabs();
        }
        self.release_terminal_if_closed();
        self.normalize_terminal_focus();
        self.save();
    }

    /// The tab strip never goes empty: reopen an untouched session (or the one
    /// mid-turn) before creating another, so repeated closes do not pile up sessions.
    fn reopen_after_last_tab_closed(&mut self) {
        let reuse = self
            .sessions
            .iter()
            .position(|session| session.messages.is_empty() && session.title == NEW_SESSION_TITLE)
            .or_else(|| self.busy().then(|| self.active_index()));
        match reuse {
            Some(index) if index < self.sessions.len() => self.select_session(index),
            _ => self.new_session(),
        }
    }

    /// Show the active session's chat in the centre.
    pub fn select_center_chat(&mut self) {
        let active_id = self
            .active_session()
            .map(|session| session.id.clone())
            .filter(|id| !id.is_empty());
        if let Some(id) = active_id {
            self.bench.show_in_primary(TabKind::Session(id));
        }
        self.set_focused_group(PRIMARY_GROUP);
        self.sync_open_tabs();
        self.normalize_terminal_focus();
    }

    /// Terminal focus needs a live, visible terminal; an exited shell hands focus back to the chat.
    pub(super) fn normalize_terminal_focus(&mut self) {
        if self.focus() == FocusArea::Terminal && !self.terminal_visible_live() {
            self.set_focus(FocusArea::Chat);
        }
    }

    /// Close a special tab (settings, inbox) and fall back to the chat when it was showing.
    pub(super) fn close_special_tab(&mut self, kind: TabKind) {
        self.set_focused_group(PRIMARY_GROUP);
        let closed = self.bench.close(&kind);
        if closed.removed {
            self.note_tab_closed(kind.clone());
        }
        if closed.primary_changed && !closed.primary_emptied {
            self.apply_active_tab();
        }
        self.sync_open_tabs();
    }
}

/// Whole-state consistency, for tests and debug builds: the workbench is valid and the session
/// the chat shows is the session its tab names.
#[cfg(any(test, feature = "test-support"))]
impl State {
    /// # Errors
    /// A description of the first inconsistency.
    pub fn check_invariants(&self) -> Result<(), String> {
        self.bench
            .validate()
            .map_err(|violation| format!("workbench: {violation:?}"))?;
        if let TabKind::Session(id) = self.bench.center() {
            let shown = self.active_session().map(|session| session.id.as_str());
            if shown != Some(id.as_str()) {
                return Err(format!(
                    "centre tab shows session {id:?} but active is {shown:?}"
                ));
            }
        }
        if !self.sessions.is_empty() && self.bench.primary().tabs.is_empty() {
            return Err("the tab strip is empty while sessions exist".into());
        }
        for tab in &self.bench.primary().tabs {
            if let TabKind::Session(id) = tab
                && !self.sessions.iter().any(|session| &session.id == id)
            {
                return Err(format!("tab for unknown session {id:?}"));
            }
        }
        for group in self.bench.dock().leaf_groups() {
            for tab in self
                .bench
                .group(group)
                .map_or(&[][..], |model| &model.tabs[..])
            {
                if let TabKind::Session(id) = tab
                    && !self.sessions.iter().any(|session| &session.id == id)
                {
                    return Err(format!("pane {group} has a tab for unknown session {id:?}"));
                }
            }
        }
        if let Some((session, message)) = self.turn.slot()
            && self
                .sessions
                .get(session)
                .is_none_or(|s| message >= s.messages.len())
        {
            return Err(format!(
                "streaming slot ({session}, {message}) points at nothing"
            ));
        }
        Ok(())
    }
}
