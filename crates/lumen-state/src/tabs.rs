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
/// Tab id of the diff view.
pub const DIFF_TAB: &str = "__diff__";
/// Tab id of the embedded browser.
pub const BROWSER_TAB: &str = "__browser__";
/// Prefix of an editor tab id; the buffer's path follows.
pub const EDITOR_TAB_PREFIX: &str = "__editor__:";

/// Map a tab id (session id or one of the special tab ids) to its tab kind.
fn tab_kind_from_id(id: &str) -> TabKind {
    match id {
        SETTINGS_TAB => TabKind::Settings,
        INBOX_TAB => TabKind::Inbox,
        TERMINAL_TAB => TabKind::Terminal,
        TASKS_TAB => TabKind::Tasks,
        PULL_REQUEST_TAB => TabKind::PullRequest,
        DIFF_TAB => TabKind::Diff,
        BROWSER_TAB => TabKind::Browser,
        other => match other.strip_prefix(EDITOR_TAB_PREFIX) {
            Some(path) => TabKind::Editor(path.to_owned()),
            None => TabKind::Session(other.to_owned()),
        },
    }
}

pub(super) fn tab_id_from_kind(kind: &TabKind) -> String {
    match kind {
        TabKind::Settings => SETTINGS_TAB.to_owned(),
        TabKind::Inbox => INBOX_TAB.to_owned(),
        TabKind::Terminal => TERMINAL_TAB.to_owned(),
        TabKind::Tasks => TASKS_TAB.to_owned(),
        TabKind::PullRequest => PULL_REQUEST_TAB.to_owned(),
        TabKind::Diff => DIFF_TAB.to_owned(),
        TabKind::Browser => BROWSER_TAB.to_owned(),
        TabKind::Editor(path) => format!("{EDITOR_TAB_PREFIX}{path}"),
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
        "tab.diff" => Some(TabKind::Diff),
        "tab.browser" => Some(TabKind::Browser),
        other => {
            if let Some(path) = other.strip_prefix("tab.editor.") {
                return (!path.is_empty()).then(|| TabKind::Editor(path.to_owned()));
            }
            other
                .strip_prefix("tab.session.")
                .filter(|id| !id.is_empty())
                .map(|id| TabKind::Session(id.to_owned()))
        }
    }
}

pub(super) fn group_from_dock_key(key: &str) -> Option<u32> {
    let rest = key.strip_prefix("dock.")?;
    let (group, _) = rest.split_once('.')?;
    group.parse::<u32>().ok()
}

/// Element key of a primary tab (`tab.session.<id>`, `tab.settings`, ...).
pub(super) fn primary_tab_key(kind: &TabKind) -> String {
    match kind {
        TabKind::Settings => "tab.settings".to_owned(),
        TabKind::Inbox => "tab.inbox".to_owned(),
        TabKind::Terminal => "tab.terminal".to_owned(),
        TabKind::Tasks => "tab.tasks".to_owned(),
        TabKind::PullRequest => "tab.pull_request".to_owned(),
        TabKind::Diff => "tab.diff".to_owned(),
        TabKind::Browser => "tab.browser".to_owned(),
        TabKind::Editor(path) => format!("tab.editor.{path}"),
        TabKind::Session(id) => format!("tab.session.{id}"),
    }
}

/// Element key of a tab in a dock group (`dock.<n>.tab.<kind>`).
pub(super) fn dock_tab_key(group: u32, kind: &TabKind) -> String {
    match kind {
        TabKind::Settings => format!("dock.{group}.tab.settings"),
        TabKind::Inbox => format!("dock.{group}.tab.inbox"),
        TabKind::Terminal => format!("dock.{group}.tab.terminal"),
        TabKind::Tasks => format!("dock.{group}.tab.tasks"),
        TabKind::PullRequest => format!("dock.{group}.tab.pull_request"),
        TabKind::Diff => format!("dock.{group}.tab.diff"),
        TabKind::Browser => format!("dock.{group}.tab.browser"),
        TabKind::Editor(path) => format!("dock.{group}.tab.editor.{path}"),
        TabKind::Session(id) => format!("dock.{group}.tab.session.{id}"),
    }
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
            TabKind::Editor(_) => CenterTab::Editor,
            TabKind::Diff => CenterTab::Diff,
            TabKind::Browser => CenterTab::Browser,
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
        let centre = self.bench.center().clone();
        if centre != TabKind::Browser
            && self.browser_ui.open
            && self.bench.contains(&TabKind::Browser)
        {
            self.browser_hide_panel();
        }
        match centre {
            TabKind::Settings | TabKind::Inbox | TabKind::Tasks | TabKind::PullRequest => {}
            TabKind::Diff => {}
            TabKind::Browser => {
                if !self.browser_ui.open {
                    self.browser_show_panel();
                }
            }
            TabKind::Editor(path) => {
                if let Some(index) = self.editor_tab_for_path(&path) {
                    self.switch_editor_tab(index);
                    self.set_focus(FocusArea::Viewer);
                } else if !self.restoring_buffers() && self.tree.pending_open == 0 {
                    self.bench.close(&TabKind::Editor(path));
                    self.select_center_chat();
                }
            }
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
        self.select_tab_kind_inner(kind);
        self.sync_centre_tabs();
    }

    fn select_tab_kind_inner(&mut self, kind: TabKind) {
        match &kind {
            TabKind::Settings => self.show_settings(),
            TabKind::Inbox => self.open_inbox(),
            TabKind::Tasks => self.open_tasks(),
            TabKind::PullRequest => {
                self.open_forge_page(TabKind::PullRequest);
                self.reload_forge_pr();
            }
            TabKind::Editor(path) => {
                self.select_editor_centre_tab(path);
                self.save();
            }
            TabKind::Diff => {
                self.bench.show_in_primary(TabKind::Diff);
                self.set_focus(FocusArea::Viewer);
                self.save();
            }
            TabKind::Browser => {
                self.bench.show_in_primary(TabKind::Browser);
                self.apply_active_tab();
                self.save();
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
        let order: Vec<TabKind> = match self.settings_ui.prefs.tab_order {
            crate::TabOrder::MostRecent => self.tab_mru_order(),
            crate::TabOrder::Position => self.tabs().tabs.clone(),
        };
        let len = order.len();
        if len <= 1 {
            return;
        }
        let current = order
            .iter()
            .position(|tab| *tab == self.tabs().active)
            .unwrap_or(0);
        let target_index = if self.settings_ui.prefs.tab_order == crate::TabOrder::MostRecent {
            if delta >= 0 { 1 } else { len - 1 }
        } else {
            ((current as i32 + delta).rem_euclid(len as i32)) as usize
        };
        let Some(kind) = order.get(target_index).cloned() else {
            return;
        };
        self.select_tab_kind(kind.clone());
        let items: Vec<crate::TabSwitcherItem> = order
            .iter()
            .map(|tab| crate::TabSwitcherItem {
                label: self.tab_label(tab),
                detail: String::new(),
                active: *tab == kind,
                dirty: false,
                pinned: self.tabs().is_pinned(tab),
                preview: false,
            })
            .collect();
        self.show_tab_switcher(items, target_index);
    }

    /// Display name of a tab kind for the switcher and confirmation dialogs.
    pub(crate) fn tab_label(&self, kind: &TabKind) -> String {
        if let Some(title) = self.tab_title_override(kind) {
            return title.to_owned();
        }
        match kind {
            TabKind::Settings => crate::i18n::tr("tab.settings"),
            TabKind::Inbox => crate::i18n::tr("tab.inbox"),
            TabKind::Tasks => crate::i18n::tr("tab.tasks"),
            TabKind::PullRequest => crate::i18n::tr("tab.pull_request"),
            TabKind::Terminal => self.terminal_tab_label(),
            TabKind::Diff => crate::i18n::tr("tab.diff"),
            TabKind::Browser => crate::i18n::tr("tab.browser"),
            TabKind::Editor(path) => path.rsplit('/').next().unwrap_or(path).to_owned(),
            TabKind::Session(id) => self
                .sessions
                .iter()
                .find(|session| &session.id == id)
                .map(|session| session.title.clone())
                .unwrap_or_default(),
        }
    }

    /// Ask before closing a pinned session/dock tab when the setting is on.
    pub(crate) fn guard_pinned_tab_close(&mut self, group: u32, kind: &TabKind) -> bool {
        let pinned = if group == PRIMARY_GROUP {
            self.tabs().is_pinned(kind)
        } else {
            self.bench
                .group(group)
                .is_some_and(|model| model.is_pinned(kind))
        };
        if !pinned || !self.settings_ui.prefs.confirm_close_pinned {
            return false;
        }
        let key = if group == PRIMARY_GROUP {
            primary_tab_key(kind)
        } else {
            dock_tab_key(group, kind)
        };
        let label = self.tab_label(kind);
        self.open_confirm_close_pinned_tab(&key, &label);
        true
    }

    /// Close the tab named by a tab strip element key after its pinned-tab confirmation.
    pub(crate) fn close_pinned_tab_key(&mut self, key: &str) -> bool {
        if self.close_pinned_editor_tab_key(key) {
            return true;
        }
        let Some((group, kind)) = parse_dock_tab_key(key) else {
            return false;
        };
        let present = if group == PRIMARY_GROUP {
            self.bench.primary().tabs.contains(&kind)
        } else {
            self.bench
                .group(group)
                .is_some_and(|model| model.tabs.contains(&kind))
        };
        if !present {
            return false;
        }
        if group == PRIMARY_GROUP {
            self.close_tab_confirmed(&tab_id_from_kind(&kind));
        } else {
            self.close_group_tab_confirmed(group, &kind);
        }
        true
    }

    /// Middle-click on a tab pill closes it without switching to it: primary strip keys
    /// (`tab.session.<id>`, `tab.settings`, ...) and split-pane keys (`dock.<n>.tab.<kind>`).
    /// Close buttons and pane controls are not tab keys and stay inert.
    pub fn handle_tab_middle_click(&mut self, key: Option<&str>) -> bool {
        let Some(key) = key else {
            return false;
        };
        let Some((group, kind)) = parse_dock_tab_key(key) else {
            return false;
        };
        let present = if group == PRIMARY_GROUP {
            self.bench.primary().tabs.contains(&kind)
        } else {
            self.bench
                .group(group)
                .is_some_and(|model| model.tabs.contains(&kind))
        };
        if !present {
            return false;
        }
        let pinned = if group == PRIMARY_GROUP {
            self.bench.primary().is_pinned(&kind)
        } else {
            self.bench
                .group(group)
                .is_some_and(|model| model.is_pinned(&kind))
        };
        if pinned {
            return false;
        }
        self.close_group_tab(group, &kind);
        true
    }

    pub fn close_tab(&mut self, id: &str) {
        let kind = tab_kind_from_id(id);
        if self.guard_pinned_tab_close(PRIMARY_GROUP, &kind) {
            return;
        }
        self.close_tab_confirmed(id);
    }

    pub(crate) fn close_tab_confirmed(&mut self, id: &str) {
        let kind = tab_kind_from_id(id);
        match &kind {
            TabKind::Editor(path) => {
                self.close_editor_centre_tab(path);
                return;
            }
            TabKind::Diff => {
                self.close_diff_centre_tab();
                return;
            }
            TabKind::Browser => {
                self.browser_close_panel();
                return;
            }
            _ => {}
        }
        if kind == TabKind::Terminal && self.terminal_close_needs_confirm() {
            return;
        }
        if let TabKind::Session(session_id) = &kind {
            let running = self.busy()
                && self
                    .active_session()
                    .is_some_and(|session| &session.id == session_id);
            if self.close_needs_second_ask(&kind, running) {
                self.status = crate::status::StatusMessage::info(crate::i18n::tr(
                    "state.msg.chat_is_running_close_the_tab_again_to_stop_it",
                ));
                return;
            }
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
        if self.guard_pinned_tab_close(PRIMARY_GROUP, &kind) {
            return;
        }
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
