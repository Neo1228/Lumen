//! Terminal tab/session glue.
//!
//! Lifecycle: a terminal tab owns one shell. Closing the last terminal tab (or `/terminal
//! close`) snapshots the scrollback to disk, then stops the shell and its whole process tree.
//! Quitting the app does not: the first terminal of each pane lives in the terminal daemon
//! (`terminal/persist.rs`) and the next run joins it again. An exited shell stays on screen with
//! its exit status until it is restarted (Enter or the Restart button).

mod remote;
mod restore;
mod state_cmds;
mod tab_state;
pub(crate) use self::restore::{restore_first_snapshot, trim_shared_indent};
pub use self::tab_state::TerminalTabInfo;
use self::tab_state::tab_title;
pub(crate) use self::tab_state::{MobileViewport, TerminalState, TerminalTabState};

mod actions;
mod cwd;
mod floating;
mod history;
pub(crate) mod images;
mod park;
mod paste;
mod persist;
mod pointer;
mod rename;
mod search;
mod tab_menu;
// The harness runs POSIX shell probes (`stty raw`, `cat -v`, `trap`) on a Unix PTY; `ConPTY`
// re-encodes the escape sequences they assert on, so Windows runs `tests_portable` only.
#[cfg(test)]
#[cfg(unix)]
mod tests;
#[cfg(test)]
#[cfg(unix)]
mod tests_actions;
#[cfg(test)]
mod tests_portable;
#[cfg(test)]
mod tests_round25;
#[cfg(test)]
mod tests_round27;
#[cfg(test)]
mod tests_round28;
mod view;

use std::cell::Cell;
use std::path::Path;
use std::time::{Duration, Instant};

use lumen_core::dock::PRIMARY_GROUP;
use lumen_core::jobs::{Job, JobPoll};
use lumen_core::tabs::TabKind;
use lumen_core::timeutil::now_secs;
use lumen_terminal::terminal::{TerminalLink, TerminalPalette, TerminalSession};
use lumen_terminal::terminal_store::RemoteTerminal;

pub(crate) use self::actions::LINK_MENU_KEY;
pub use self::actions::TerminalAction;
pub use self::floating::FloatingBounds;
pub(crate) use self::floating::FloatingTerminalState;
pub(crate) use self::floating::drag_bounds as floating_drag_bounds;
pub(crate) use self::park::ParkedTerminals;
pub(crate) use self::tab_menu::TAB_COLOR_NAMES;
pub use self::view::{
    GridRect, HistoryPickerView, PastePromptView, RenameView, SearchBarView, TerminalGrid,
    TerminalView,
};

/// Key of the floating panel's [`TerminalState`] in `term_panes` and `State::terms.term.group`.
pub(crate) const FLOATING_GROUP: u32 = u32::MAX - 1;

use crate::State;
use crate::status::StatusMessage;
use crate::types::{CenterTab, FocusArea, PickerKind, TerminalScreen};

/// Rows of output "Copy terminal output" puts on the clipboard at most.
const TRANSCRIPT_LINES: usize = 20_000;
/// Window during which a second close request confirms a busy terminal close.
const CLOSE_CONFIRM_WINDOW: Duration = Duration::from_secs(5);
/// How long a terminal bell keeps its pane highlighted.
const BELL_FLASH: Duration = Duration::from_millis(180);

impl State {
    /// The dock group whose terminal state should currently be synced into `self.terms.term`.
    ///
    /// The focused group wins while it shows the terminal; otherwise the group whose active
    /// tab is the terminal; otherwise the group that owns the terminal tab; primary last.
    pub(super) fn active_terminal_group(&self) -> u32 {
        if self.terms.floating.open {
            return FLOATING_GROUP;
        }
        let focused = self.focused_dock_group();
        if self
            .layout
            .bench
            .group(focused)
            .is_some_and(|model| model.active == TabKind::Terminal)
        {
            return focused;
        }
        if let Some(group) = self.dock().leaf_groups().into_iter().find(|group| {
            *group != PRIMARY_GROUP
                && self
                    .dock()
                    .group(*group)
                    .is_some_and(|model| model.active == TabKind::Terminal)
        }) {
            return group;
        }
        if self.center_tab() == CenterTab::Terminal {
            return PRIMARY_GROUP;
        }
        self.layout
            .bench
            .group_of(&TabKind::Terminal)
            .unwrap_or(self.terms.term.group)
    }

    fn group_has_terminal_tab(&self, group: u32) -> bool {
        self.layout
            .bench
            .group(group)
            .is_some_and(|model| model.tabs.contains(&TabKind::Terminal))
    }

    /// Move the active pane's terminal state into `self.terms.term`, stashing the previous owner's
    /// state in `term_panes` while its pane still holds the terminal tab. This keeps per-pane
    /// session and tab lists independent. The caller polls `sync_terminal_pane` before work.
    pub(super) fn sync_terminal_pane(&mut self) {
        let target = self.active_terminal_group();
        if target == self.terms.term.group {
            return;
        }
        let old_group = self.terms.term.group;
        let mut next = self.terms.term_panes.remove(&target).unwrap_or_default();
        next.group = target;
        std::mem::swap(&mut self.terms.term, &mut next);
        self.terms.term.group = target;
        next.group = old_group;
        if self.group_has_terminal_tab(old_group) {
            self.terms.term_panes.insert(old_group, next);
        } else {
            next.shutdown();
        }
        // A pane that has never had a shell (new split) starts one once the terminal shows.
        if self.terms.term.session.is_none()
            && self.terms.term.tabs.is_empty()
            && self.terms.term.restored.is_none()
            && self.center_tab() != CenterTab::Terminal
            && self
                .dock()
                .group(target)
                .is_some_and(|model| model.active == TabKind::Terminal)
        {
            // A pane restored from the previous run joins its running shell, else shows its
            // saved screen until restarted.
            let tab_id = self.pane_session_key();
            let snapshot = lumen_terminal::terminal_store::restore_all(&self.host.data_dir)
                .into_iter()
                .find(|snapshot| snapshot.tab_id == tab_id);
            if let Some(snapshot) = snapshot {
                if !self.reattach_restored(&snapshot) {
                    self.show_restored(snapshot);
                }
            } else {
                let (rows, cols) = self.terminal_grid_size();
                match self.open_configured_shell(rows, cols) {
                    Ok(session) => {
                        self.terms.term.session = Some(session);
                        self.terms.term.run_of = None;
                        self.terms.term.grid = (rows, cols);
                        self.terms.term.dirty = true;
                    }
                    Err(err) => self.terms.terminal_error = Some(err),
                }
            }
        }
    }

    /// After a split moves the terminal into a new group, keep the running session there when
    /// the old group no longer has a terminal tab (it was only a placeholder owner).
    pub(super) fn adopt_split_terminal_pane(&mut self) {
        let target = self.active_terminal_group();
        if target == self.terms.term.group || self.terms.term_panes.contains_key(&target) {
            return;
        }
        if !self.group_has_terminal_tab(self.terms.term.group) {
            self.terms.term.group = target;
        }
    }

    /// A terminal tab closes by stopping its PTY, asking first only while a
    /// foreground command runs. Returns true when this close must wait for a second
    /// request (status explains); a repeat within five seconds proceeds.
    pub(super) fn terminal_close_needs_confirm(&mut self) -> bool {
        let busy = self
            .terms
            .term
            .session
            .as_ref()
            .is_some_and(TerminalSession::foreground_busy)
            || self.terms.term.tabs.iter().any(|tab| {
                tab.session
                    .as_ref()
                    .is_some_and(TerminalSession::foreground_busy)
            })
            || self.terms.term_panes.values().any(|pane| {
                pane.session
                    .as_ref()
                    .is_some_and(TerminalSession::foreground_busy)
                    || pane.tabs.iter().any(|tab| {
                        tab.session
                            .as_ref()
                            .is_some_and(TerminalSession::foreground_busy)
                    })
            });
        self.confirm_terminal_close(busy)
    }

    /// Closing only the active tab stops only that shell, so another tab's command must not block it.
    fn terminal_active_close_needs_confirm(&mut self) -> bool {
        let busy = self
            .terms
            .term
            .session
            .as_ref()
            .is_some_and(TerminalSession::foreground_busy);
        self.confirm_terminal_close(busy)
    }

    pub(crate) fn confirm_terminal_close(&mut self, busy: bool) -> bool {
        if !busy || !self.app.settings_ui.prefs.confirm_close_running {
            self.terms.term.close_armed = None;
            return false;
        }
        if self
            .terms
            .term
            .close_armed
            .is_some_and(|armed| armed.elapsed() < CLOSE_CONFIRM_WINDOW)
        {
            self.terms.term.close_armed = None;
            return false;
        }
        self.terms.term.close_armed = Some(Instant::now());
        self.status = StatusMessage::info(lumen_i18n::tr(
            "state.msg.terminal_has_a_running_command_close_the_tab_again_to_stop_it",
        ));
        true
    }

    pub(super) fn terminal_tab_open(&self) -> bool {
        self.terms.floating.open
            || self.tabs().tabs.contains(&TabKind::Terminal)
            || self.dock().leaf_groups().into_iter().any(|group| {
                group != PRIMARY_GROUP
                    && self
                        .dock()
                        .group(group)
                        .is_some_and(|model| model.tabs.contains(&TabKind::Terminal))
            })
    }

    /// With no terminal tab left anywhere the PTY has no owner: snapshot it, then
    /// stop the shell and its whole process tree (the daemon session too).
    pub(super) fn release_terminal_if_closed(&mut self) {
        self.terms.term.close_armed = None;
        // The floating panel owns the active shell while open; closing a dock tab must not
        // stop it (the dock state waits in `term_panes`).
        if self.terms.floating.open {
            return;
        }
        if self.terminal_tab_open()
            || (self.terms.term.session.is_none()
                && self.terms.term.tabs.is_empty()
                && self.terms.term_panes.is_empty())
        {
            return;
        }
        let (rows, cols) = self.terms.term.grid;
        let now = now_secs();
        self.persist_terminal_snapshot(rows, cols, now);
        let ended = self
            .terminal_remote()
            .into_iter()
            .chain(
                self.terms
                    .term
                    .tabs
                    .iter()
                    .filter_map(|tab| tab.remote.clone()),
            )
            .collect();
        self.end_remote_shells(ended);
        if let Some(mut session) = self.terms.term.session.take() {
            session.kill();
        }
        for tab in self.terms.term.tabs.drain(..) {
            if let Some(mut session) = tab.session {
                session.kill();
            }
        }
        self.terms.term.tab_index = 0;
        self.terms.term.title = None;
        self.terms.term.remote = None;
        self.terms.term.cwd = Default::default();
        self.terms.term.forget_restored();
        self.terms.term.dirty = false;
        for pane in self.terms.term_panes.values_mut() {
            pane.shutdown();
        }
        self.terms.term_panes.clear();
    }

    /// Terminal cell width and row height from the font-size preference. The view measures the
    /// real monospace advance; these estimates keep the PTY sized before the first frame and
    /// when the terminal is hidden.
    pub(super) fn terminal_metrics(&self) -> (f32, f32) {
        let font = self.terminal_font_px();
        ((font * 0.6).max(1.0), self.terminal_row_px())
    }

    /// The named palette chosen in preferences.
    pub fn terminal_palette(&self) -> TerminalPalette {
        self.app.settings_ui.prefs().terminal_palette()
    }

    pub(super) fn terminal_grid_size(&self) -> (u16, u16) {
        if let Some(fit) = self.terms.term.mobile_viewport {
            return (fit.rows, fit.cols);
        }
        let (cell_w, row_h) = self.terminal_metrics();
        // The view knows exactly how many cells it drew; estimates are for before the first
        // frame and for tests without a view.
        if let Some(grid) = self.reported_terminal_grid() {
            return (grid.rows.clamp(6, 80), grid.cols.clamp(30, 240));
        }
        if self.terms.term.session.is_some() && self.terms.term.grid != (0, 0) {
            // Not drawn right now (hidden): keep the PTY at the size it has.
            return self.terms.term.grid;
        }
        // Prefer the actual dock pane geometry so embedded split terminals do
        // not wrap against the full-window grid height.
        if let Some(rect) = self
            .dock()
            .leaf_groups()
            .into_iter()
            .find(|group| {
                *group != PRIMARY_GROUP
                    && self
                        .dock()
                        .group(*group)
                        .is_some_and(|model| model.active == TabKind::Terminal)
            })
            .and_then(|group| self.dock_geometry_abs().group(group))
        {
            let cols = (((rect.w - 44.0) / cell_w).floor() as u16).clamp(30, 240);
            let rows = (((rect.h - 145.0) / row_h).floor() as u16).clamp(6, 80);
            return (rows, cols);
        }
        let widths = self.layout_widths();
        let main = widths.main.max(260.0);
        let card_w = (main - if widths.inspector > 0.0 { 0.0 } else { 6.0 }).max(320.0);
        let card_h = (self.content_height() - lumen_core::layout::APP_HEADER_H - 6.0).max(0.0);
        let body_h = (card_h - lumen_core::layout::STATUS_H).max(180.0);
        let lane_w = (card_w - 64.0)
            .clamp(360.0, lumen_core::layout::CHAT_MAX_WIDTH)
            .min((card_w - 32.0).max(0.0));
        let cols = (((lane_w - 28.0) / cell_w).floor() as u16).clamp(30, 240);
        let rows = (((body_h - 97.0) / row_h).floor() as u16).clamp(6, 80);
        (rows, cols)
    }

    pub(super) fn toggle_terminal(&mut self) {
        if self.center_tab() == CenterTab::Terminal {
            self.select_center_chat();
        } else {
            self.open_terminal();
        }
    }

    pub fn open_terminal(&mut self) {
        self.exit_edit_mode();
        self.show_tab(TabKind::Terminal);
        self.palette.picker = PickerKind::None;
        self.chats.searching = false;
        if self.spawn_terminal_session() {
            self.status = StatusMessage::info(lumen_i18n::tr("terminal.title"));
        }
    }

    /// Start the shell when none runs, without touching any tab. False (with the reason in the
    /// status line) when it cannot start.
    pub(super) fn spawn_terminal_session(&mut self) -> bool {
        self.sync_terminal_pane();
        if self.terms.term.session.is_some() {
            return true;
        }
        // A stopped remote screen waits for Restart: a local shell must not take its place.
        if self
            .terms
            .term
            .restored
            .as_ref()
            .is_some_and(|snapshot| snapshot.remote.is_some() && snapshot.source != "daemon")
        {
            return true;
        }
        let (rows, cols) = self.terminal_grid_size();
        match self.open_configured_shell(rows, cols) {
            Ok(session) => {
                self.terms.term.session = Some(session);
                self.terms.term.run_of = None;
                self.terms.term.forget_restored();
                self.terms.terminal_error = None;
                self.terms.term.grid = (rows, cols);
                self.terms.term.dirty = true;
                self.note_feature("terminal");
                true
            }
            Err(err) => {
                self.terms.terminal_error = Some(lumen_i18n::error_text::localize(&err));
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.terminal_failed_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
                false
            }
        }
    }

    /// Clear per-view terminal state when switching or creating a tab.
    fn reset_terminal_transient(&mut self) {
        self.terms.term.pointer = Default::default();
        self.terms.term.search = Default::default();
        self.terms.term.history = Default::default();
        self.terms.term.paste_prompt = None;
        self.terms.term.hover = None;
        self.terms.term.context_link = None;
        self.terms.term.preedit.clear();
        self.terms.term.focus_reported = None;
        self.terms.term.close_armed = None;
        self.terms.term.grid_report.set(None);
    }

    /// Number of terminal tabs in the strip (0 when no terminal exists).
    pub fn terminal_tab_count(&self) -> usize {
        self.terms.term.tab_count()
    }

    /// The window title the shell set, if any. Scenes ignore it: it names the host's user,
    /// machine and directory, and arrives whenever the shell gets round to printing it.
    pub(crate) fn shell_title(&self, session: Option<&TerminalSession>) -> Option<String> {
        session
            .filter(|_| !self.host.scene_fixed)
            .and_then(TerminalSession::title)
            .filter(|title| !title.trim().is_empty())
    }

    /// The terminal tab strip: title, active marker and exit state of every tab.
    pub fn terminal_tab_info(&self) -> Vec<TerminalTabInfo> {
        let total = self.terms.term.tab_count();
        let active = self.terms.term.active_tab_index();
        let mut out = Vec::with_capacity(total);
        for index in 0..total {
            if index == active {
                let title = tab_title(
                    self.terms.term.title.clone(),
                    self.shell_title(self.terms.term.session.as_ref()),
                    index,
                    total,
                );
                let exited = self
                    .terms
                    .term
                    .session
                    .as_ref()
                    .is_none_or(|session| session.exited);
                out.push(TerminalTabInfo {
                    title,
                    active: true,
                    exited,
                });
            } else {
                let stash = if index < active { index } else { index - 1 };
                if let Some(tab) = self.terms.term.tabs.get(stash) {
                    let title = tab_title(
                        tab.title.clone(),
                        self.shell_title(tab.session.as_ref()),
                        index,
                        total,
                    );
                    let exited = tab.session.as_ref().is_none_or(|session| session.exited);
                    out.push(TerminalTabInfo {
                        title,
                        active: false,
                        exited,
                    });
                }
            }
        }
        out
    }

    /// Open another terminal tab with its own shell, leaving the current tab running.
    pub fn terminal_new_tab(&mut self) -> bool {
        self.sync_terminal_pane();
        if self.terms.term.session.is_none()
            && self.terms.term.remote.is_none()
            && self.terms.term.tabs.iter().all(|tab| tab.session.is_none())
        {
            let started = self.spawn_terminal_session();
            if started {
                self.status = StatusMessage::info(lumen_i18n::tr("terminal.title"));
            }
            return started;
        }
        let (rows, cols) = self.terminal_grid_size();
        match self.spawn_configured_shell(rows, cols) {
            Ok(session) => {
                self.stash_into_new_tab();
                self.terms.term.session = Some(session);
                self.terms.term.run_of = None;
                self.terms.term.grid = (rows, cols);
                self.terms.term.last_save = 0;
                self.terms.term.dirty = true;
                self.terms.terminal_error = None;
                self.set_focus(FocusArea::Terminal);
                self.status = StatusMessage::info(lumen_i18n::tr("terminal.new_tab"));
                self.mark_dirty();
                true
            }
            Err(err) => {
                self.terms.terminal_error = Some(lumen_i18n::error_text::localize(&err));
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.terminal_failed_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
                false
            }
        }
    }

    /// Stash the active tab and leave an empty one at the end of the strip as the active tab.
    fn stash_into_new_tab(&mut self) {
        let old_index = self.terms.term.active_tab_index();
        let old = self.terms.term.stash_active();
        let insert = old_index.min(self.terms.term.tabs.len());
        self.terms.term.tabs.insert(insert, old);
        self.terms.term.tab_index = self.terms.term.tabs.len();
        self.terms.term.title = None;
        self.terms.term.cwd = Default::default();
        self.terms.term.forget_restored();
        self.reset_terminal_transient();
    }

    /// Activate terminal tab `index` (0-based, as shown in the strip).
    pub fn terminal_select_tab(&mut self, index: usize) {
        self.terminal_select_tab_mode(index, true);
    }

    /// Switch tabs without clearing the search bar (stepping through cross-tab hits).
    pub(super) fn terminal_select_tab_keep_search(&mut self, index: usize) {
        self.terminal_select_tab_mode(index, false);
    }

    fn terminal_select_tab_mode(&mut self, index: usize, clear_search: bool) {
        self.sync_terminal_pane();
        let total = self.terms.term.tab_count();
        let current = self.terms.term.active_tab_index();
        if index >= total || index == current {
            return;
        }
        let stash_index = if index < current { index } else { index - 1 };
        if stash_index >= self.terms.term.tabs.len() {
            return;
        }
        let target = self.terms.term.tabs.remove(stash_index);
        let old = self.terms.term.stash_active();
        let insert = if current < index {
            current
        } else {
            current - 1
        };
        let insert = insert.min(self.terms.term.tabs.len());
        self.terms.term.tabs.insert(insert, old);
        self.terms.term.load_tab(target);
        self.terms.term.tab_index = index;
        self.wake_sleeping_agent();
        if clear_search {
            self.reset_terminal_transient();
        } else {
            self.reset_terminal_transient_keep_search();
        }
        self.terms.term.dirty = true;
        self.normalize_terminal_focus();
        self.mark_dirty();
    }

    /// Like [`Self::reset_terminal_transient`] but leaves the find bar and its hits open.
    fn reset_terminal_transient_keep_search(&mut self) {
        self.terms.term.pointer = Default::default();
        self.terms.term.history = Default::default();
        self.terms.term.paste_prompt = None;
        self.terms.term.hover = None;
        self.terms.term.context_link = None;
        self.terms.term.preedit.clear();
        self.terms.term.focus_reported = None;
        self.terms.term.close_armed = None;
        self.terms.term.grid_report.set(None);
    }

    /// Step through terminal tabs with wrap-around (`delta` +1 next, -1 previous).
    pub fn terminal_cycle_tab(&mut self, delta: i32) {
        let total = self.terms.term.tab_count();
        if total <= 1 {
            return;
        }
        let current = self.terms.term.active_tab_index() as i32;
        let next = (current + delta).rem_euclid(total as i32) as usize;
        self.terminal_select_tab(next);
    }

    /// Close the active terminal tab; with one tab left this closes the terminal.
    pub fn terminal_close_active_tab(&mut self) {
        self.sync_terminal_pane();
        let total = self.terms.term.tab_count();
        if total <= 1 {
            self.terminal_close_command();
            return;
        }
        if self.terminal_active_close_needs_confirm() {
            return;
        }
        self.terms.term.close_armed = None;
        self.end_remote_shells(self.terminal_remote().into_iter().collect());
        if let Some(mut session) = self.terms.term.session.take() {
            session.kill();
        }
        let current = self.terms.term.active_tab_index();
        let next = if current < self.terms.term.tabs.len() {
            current
        } else {
            current.saturating_sub(1)
        };
        let next = next.min(self.terms.term.tabs.len().saturating_sub(1));
        let target = self.terms.term.tabs.remove(next);
        self.terms.term.load_tab(target);
        self.terms.term.tab_index = next;
        self.wake_sleeping_agent();
        self.reset_terminal_transient();
        self.terms.term.dirty = true;
        self.terms.terminal_error = None;
        self.normalize_terminal_focus();
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.closed_terminal_tab"));
        self.mark_dirty();
    }

    /// True while a live PTY is visible in the primary center or a dock group,
    /// so the window keeps polling terminal output even when no agent runs.
    pub fn terminal_split_active(&self) -> bool {
        self.dock().leaf_groups().into_iter().any(|group| {
            group != PRIMARY_GROUP
                && self
                    .dock()
                    .group(group)
                    .is_some_and(|model| model.active == TabKind::Terminal)
        })
    }

    pub(crate) fn terminal_visible_live(&self) -> bool {
        // An exited shell produces no output: let the window go back to slow idle polling.
        if self
            .terms
            .term
            .session
            .as_ref()
            .is_none_or(|terminal| terminal.exited)
        {
            return false;
        }
        if self.terms.floating.open {
            return true;
        }
        if self.center_tab() == CenterTab::Terminal || self.tabs().active == TabKind::Terminal {
            return true;
        }
        self.dock().leaf_groups().into_iter().any(|group| {
            if group == PRIMARY_GROUP {
                false
            } else {
                self.dock()
                    .group(group)
                    .is_some_and(|model| model.active == TabKind::Terminal)
            }
        })
    }

    pub fn wants_raw_tab(&self) -> bool {
        if self.browser_page_focused() {
            return true;
        }
        // Menus and pickers read Tab themselves (a menu closes, a list steps).
        self.code.edit_mode
            || self.terminal_input_active()
            || self.frame.context_menu.is_some()
            || matches!(
                self.nav_overlay(),
                crate::NavOverlay::QuickMenu | crate::NavOverlay::Board
            )
            || self.palette.picker != PickerKind::None
            || self.composer_popup_open()
    }

    /// The slash-command or `@file` popup is showing: it reads Tab, Enter, arrows and Escape.
    fn composer_popup_open(&self) -> bool {
        !self.slash_popup_rows().is_empty() || !self.mention_popup_rows().is_empty()
    }

    pub fn wants_raw_ctrl(&self) -> bool {
        self.terminal_input_active()
    }

    pub fn wants_raw_escape(&self) -> bool {
        if self.browser_wants_raw_escape() {
            return true;
        }
        self.code.edit_mode
            || self.terminal_input_active()
            || self.chats.searching
            || self.frame.context_menu.is_some()
            || self.nav_overlay_open()
            || self.palette.picker != PickerKind::None
            || self.fleet.worker_sheet.is_some()
            || self.preview.browser_ui.open
            || self.composer_popup_open()
    }

    pub(super) fn terminal_input_active(&self) -> bool {
        self.terms.term.session.is_some()
            && (self.terms.floating.open && self.focus() == FocusArea::Terminal
                || (self.center_tab() == CenterTab::Terminal && !self.viewer_pane_focused())
                || (self.focus() == FocusArea::Terminal && self.terminal_visible_live()))
    }

    pub(super) fn ensure_terminal_session(&mut self) -> bool {
        self.spawn_terminal_session()
    }
}
