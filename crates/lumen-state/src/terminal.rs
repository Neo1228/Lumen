//! Terminal tab/session glue.
//!
//! Lifecycle: a terminal tab owns one shell. Closing the last terminal tab (or `/terminal
//! close`) snapshots the scrollback to disk, then stops the shell and its whole process tree.
//! Quitting the app does not: the first terminal of each pane lives in the terminal daemon
//! (`terminal/persist.rs`) and the next run joins it again. An exited shell stays on screen with
//! its exit status until it is restarted (Enter or the Restart button).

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
        self.status = StatusMessage::info(crate::i18n::tr(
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

    pub(super) fn persist_terminal_snapshot(&mut self, rows: u16, cols: u16, now: u64) {
        // A restore in flight is rewriting the store; writing now could be overwritten (or
        // overwrite it). `dirty` stays set, so the next tick retries. One write at a time:
        // queued writes would only serialize the same in-memory snapshot twice.
        if self.terms.term.restore_job.is_some() || self.terms.term.snapshot_job.is_some() {
            return;
        }
        let Some(terminal) = self.terms.term.session.as_ref() else {
            return;
        };
        // History and screen: the store keeps the newest 500 rows, so scrollback survives a restart.
        let lines = terminal.transcript(500);
        let cursor = terminal.cursor();
        let cwd = self.ws.cwd.to_string_lossy().into_owned();
        let data_dir = self.host.data_dir.clone();
        let tab_id = self.pane_session_key();
        let session_key = terminal.persistent_key().map(str::to_owned);
        // A daemon-held shell is marked so the next run joins it.
        let socket = terminal.persistent_key().is_some().then(|| {
            lumen_terminal::daemon::socket_path(&data_dir)
                .to_string_lossy()
                .into_owned()
        });
        let remote = self.terminal_remote();
        let agent = self.terms.term.agent.as_ref().map(|agent| {
            lumen_terminal::terminal_store::RestoredAgent {
                id: agent.agent.to_owned(),
                session: agent.session.as_ref().map(|session| session.id.clone()),
                pane_key: agent.pane_key.clone(),
            }
        });
        let store = {
            let store = self
                .terms
                .term
                .store_cache
                .get_or_insert_with(|| lumen_terminal::terminal_store::load(&data_dir));
            lumen_terminal::terminal_store::upsert_live(
                store,
                lumen_terminal::terminal_store::LiveTerminal {
                    tab_id: &tab_id,
                    cwd: &cwd,
                    rows,
                    cols,
                    lines: &lines,
                    cursor,
                    pid: None,
                    now_unix: now,
                    remote: remote.as_ref(),
                    agent: agent.as_ref(),
                },
            );
            if let Some(key) = &session_key {
                lumen_terminal::terminal_store::set_remote_session(store, key, remote.as_ref());
            }
            if let Some(socket) = &socket {
                lumen_terminal::terminal_store::set_daemon_socket(store, &tab_id, socket);
            }
            store.clone()
        };
        // Serialize and fsync off the UI thread: the snapshot is already in `store_cache`, so
        // the next tick can render without waiting for disk.
        self.terms.term.last_save = now;
        self.terms.term.snapshot_job = Some(Job::spawn(move || {
            lumen_terminal::terminal_store::save(&store, &data_dir).is_ok()
        }));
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
            self.status = StatusMessage::info(crate::i18n::tr("terminal.title"));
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
                self.terms.terminal_error = Some(err.clone());
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.terminal_failed_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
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
                self.status = StatusMessage::info(crate::i18n::tr("terminal.title"));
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
                self.status = StatusMessage::info(crate::i18n::tr("terminal.new_tab"));
                self.mark_dirty();
                true
            }
            Err(err) => {
                self.terms.terminal_error = Some(err.clone());
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.terminal_failed_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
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
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.closed_terminal_tab"));
        self.mark_dirty();
    }

    /// The agent the Restart button of a stopped screen would resume.
    pub fn terminal_resume_agent(&self) -> Option<&str> {
        let agent = self.terms.term.restored.as_ref()?.agent.as_ref()?;
        self.agent_cli(&agent.id).map(|cli| cli.name)
    }

    pub fn terminal_restart(&mut self) {
        self.sync_terminal_pane();
        if let Some(remote) = self.terminal_remote() {
            self.reconnect_remote_terminal(&remote);
            return;
        }
        let had_session = match self.terms.term.session.take() {
            Some(mut session) => {
                session.kill();
                true
            }
            None => false,
        };
        // A stopped agent screen restarts the agent, in its own conversation when it had one.
        let stopped_agent = self
            .terms
            .term
            .restored
            .as_ref()
            .filter(|snapshot| snapshot.source != "daemon")
            .and_then(|snapshot| snapshot.agent.clone())
            .filter(|_| self.terms.term.session.is_none());
        if let Some(agent) = stopped_agent {
            self.terms.term.forget_restored();
            self.terms.terminal_error = None;
            match &agent.session {
                Some(session) => self.resume_agent_session(&agent.id, session),
                None => self.launch_agent_cli(&agent.id),
            };
            return;
        }
        // "Restart" on a restored screen must not end a daemon shell that is still running.
        let rejoin = !had_session
            && self
                .terms
                .term
                .restored
                .as_ref()
                .is_some_and(|snapshot| snapshot.source == "daemon");
        self.terms.term.forget_restored();
        self.terms.terminal_error = None;
        let (rows, cols) = self.terminal_grid_size();
        let started = if rejoin {
            self.open_configured_shell(rows, cols)
        } else {
            self.spawn_configured_shell(rows, cols)
        };
        match started {
            Ok(session) => {
                self.terms.term.session = Some(session);
                self.terms.term.run_of = None;
                self.terms.term.grid = (rows, cols);
                self.terms.term.dirty = true;
                self.status = StatusMessage::info(crate::i18n::tr("state.msg.terminal_restarted"));
            }
            Err(err) => {
                self.terms.terminal_error = Some(err.clone());
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.terminal_failed_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
            }
        }
        self.mark_dirty();
    }

    /// Jump to the previous (`older`) or next prompt marker from OSC 133 shell integration.
    pub fn terminal_jump_prompt(&mut self, older: bool) -> bool {
        self.sync_terminal_pane();
        let moved = self
            .terms
            .term
            .session
            .as_mut()
            .is_some_and(|session| session.jump_prompt(older));
        if moved {
            self.terms.term.hover = None;
            self.terms.term.dirty = true;
        }
        moved
    }

    /// Copy the output of the last finished command (`C`..`D` OSC 133 marks) to the clipboard.
    pub fn terminal_copy_last_output(&mut self) {
        self.sync_terminal_pane();
        let output = self
            .terms
            .term
            .session
            .as_ref()
            .and_then(TerminalSession::last_command_output);
        let Some(output) = output else {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.no_finished_command_output_yet"));
            return;
        };
        if output.is_empty() {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.last_command_produced_no_output"));
            return;
        }
        let count = output.chars().count();
        self.status = StatusMessage::from(if self.clipboard_set(&output) {
            crate::i18n::tr_args(
                "a11y_i18n.plural.state.msg.copied_last_command_output_count_characters",
                &[(
                    "count",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                )],
            )
        } else {
            crate::status::copy_failed().to_owned()
        });
    }

    /// Scroll the terminal view through its history: positive rows go towards older output.
    /// True when the view moved (a redraw is due).
    pub fn terminal_scroll(&mut self, rows: i32) -> bool {
        let Some(terminal) = self.terms.term.session.as_mut() else {
            return false;
        };
        let before = terminal.view_offset();
        terminal.scroll_view(rows);
        terminal.view_offset() != before
    }

    /// Jump the view back to the live screen when the user types and the setting is on.
    pub(super) fn terminal_snap_to_bottom(&mut self) {
        if !self.pane_prefs().terminal_scroll_on_input {
            return;
        }
        if let Some(session) = self.terms.term.session.as_mut()
            && session.view_offset() > 0
        {
            session.scroll_to_bottom();
            self.terms.term.dirty = true;
        }
    }

    /// Selected terminal text as it goes on the clipboard: with "trim indentation on copy" the
    /// leading whitespace every non-blank line shares is removed.
    pub(crate) fn terminal_copy_payload(&self, text: String) -> String {
        if self.pane_prefs().terminal_trim_indent_copy {
            trim_shared_indent(&text)
        } else {
            text
        }
    }

    pub(super) fn terminal_send(&mut self, bytes: &[u8]) {
        self.sync_terminal_pane();
        if let Some(terminal) = self.terms.term.session.as_mut() {
            terminal.write(bytes);
        }
        if self.terms.term.broadcast {
            for pane in self.terms.term_panes.values_mut() {
                if pane.broadcast
                    && let Some(terminal) = pane.session.as_mut()
                {
                    terminal.write(bytes);
                }
            }
        }
    }

    pub fn terminal_screen(&self) -> Option<TerminalScreen> {
        if let Some(terminal) = self.terms.term.session.as_ref() {
            return Some((
                terminal.lines(),
                terminal.cursor(),
                terminal.cursor_visible(),
                terminal.exited,
            ));
        }
        self.terms
            .term
            .restored
            .as_ref()
            .map(|snapshot| (snapshot.scrollback.clone(), snapshot.cursor, false, true))
    }

    /// The toolbar's copy button and the context menu: the whole terminal output (history and
    /// screen), or what is on the restored screen.
    pub fn terminal_copy(&mut self) {
        self.sync_terminal_pane();
        let text = match self.terms.term.session.as_ref() {
            Some(session) => session.transcript(TRANSCRIPT_LINES).join("\n"),
            None => self
                .terminal_screen()
                .map(|(lines, ..)| lines.join("\n"))
                .unwrap_or_default(),
        };
        let ok = self.clipboard_set(&text);
        self.status = StatusMessage::from(if ok {
            crate::i18n::tr("state.msg.copied_terminal_output")
        } else {
            crate::status::copy_failed().to_owned()
        });
    }

    /// Cmd+C: copy the selection; with nothing selected the shell gets Ctrl+C, as in iTerm2 and
    /// Terminal.app's "interrupt" behaviour on an empty selection.
    pub(super) fn terminal_copy_or_interrupt(&mut self) {
        let selected = self
            .terms
            .term
            .session
            .as_ref()
            .and_then(TerminalSession::selected_text);
        match selected {
            Some(text) => {
                let text = self.terminal_copy_payload(text);
                let count = text.chars().count();
                self.status = StatusMessage::from(if self.clipboard_set(&text) {
                    crate::i18n::tr_args(
                        "a11y_i18n.plural.state.msg.copied_count_characters",
                        &[(
                            "count",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                        )],
                    )
                } else {
                    crate::status::copy_failed().to_owned()
                });
            }
            None => self.terminal_send(b"\x03"),
        }
    }

    /// A mobile client's lease on the active terminal's grid. `restore_at` is set when the last
    /// subscriber leaves and the user chose a finite auto-restore delay; `None` means the grid
    /// stays at the phone size until desktop explicitly reclaims it.
    pub(crate) fn terminal_mobile_viewport(&mut self, cols: u16, rows: u16) -> (u16, u16) {
        self.sync_terminal_pane();
        let cols = cols.clamp(30, 240);
        let rows = rows.clamp(6, 80);
        if self.terms.term.mobile_viewport.is_none() {
            self.terms.term.mobile_previous_grid = Some(self.terminal_grid_size());
        }
        self.terms.term.mobile_viewport = Some(MobileViewport {
            cols,
            rows,
            restore_at: None,
        });
        self.terms.term.dirty = true;
        (rows, cols)
    }

    /// The last mobile subscriber left: hold the phone grid now and restore after the configured
    /// delay, or indefinitely when the setting is `indefinite`.
    pub(crate) fn terminal_release_mobile_viewport(&mut self, now: Instant) -> bool {
        let Some(fit) = self.terms.term.mobile_viewport.as_mut() else {
            return false;
        };
        let delay = match self.app.settings_ui.workflow.mobile_auto_restore.as_str() {
            "60s" => Some(Duration::from_secs(60)),
            "5m" => Some(Duration::from_secs(300)),
            "30m" => Some(Duration::from_secs(1800)),
            _ => None,
        };
        fit.restore_at = delay.map(|delay| now + delay);
        true
    }

    /// Explicit desktop restore: drop any mobile lease and return the terminal to the pane grid
    /// on the next poll.
    pub(crate) fn terminal_restore_for_desktop(&mut self) -> bool {
        let held = self.terms.term.mobile_viewport.is_some();
        if held {
            self.restore_mobile_viewport();
        }
        held
    }

    /// Drop the phone grid and put the PTY back on the desktop grid captured when the lease began.
    fn restore_mobile_viewport(&mut self) {
        self.terms.term.mobile_viewport = None;
        if let Some((rows, cols)) = self.terms.term.mobile_previous_grid.take() {
            self.terms.term.grid = (rows, cols);
            if let Some(session) = self.terms.term.session.as_mut() {
                session.resize(rows, cols);
            }
            self.terms.term.dirty = true;
        }
    }

    /// `(cols, rows, holds_after_leave, restoring_at)` for the IPC viewport query.
    pub(crate) fn terminal_mobile_viewport_info(&self) -> (u16, u16, bool, Option<Instant>) {
        let (rows, cols) = self.terminal_grid_size();
        match self.terms.term.mobile_viewport {
            Some(fit) => (fit.cols, fit.rows, fit.restore_at.is_none(), fit.restore_at),
            None => (cols, rows, false, None),
        }
    }

    /// The terminal has the keyboard (its cursor is drawn solid, focus events go to the program).
    pub fn terminal_has_focus(&self) -> bool {
        self.terminal_input_active()
    }

    /// The "jump to bottom" chip: back to the live screen.
    pub fn terminal_jump_to_bottom(&mut self) {
        self.sync_terminal_pane();
        if let Some(session) = self.terms.term.session.as_mut() {
            session.scroll_to_bottom();
        }
        self.terms.term.hover = None;
    }

    /// Cmd+A: select the whole scrollback and screen.
    pub(super) fn terminal_select_all(&mut self) {
        if let Some(session) = self.terms.term.session.as_ref() {
            session.select_all();
        }
    }

    /// Typed text reaches the shell as keystrokes; a multi-character or multi-line chunk is a
    /// paste (the window delivers a clipboard paste as one `Text`), which is sanitised and
    /// bracketed when the program asked for it.
    pub(super) fn terminal_text(&mut self, text: &str) {
        self.terms.term.preedit.clear();
        self.terminal_snap_to_bottom();
        // A JIS keyboard's yen key types U+00A5; shells want the backslash it stands for.
        if self.pane_prefs().terminal_jis_yen && matches!(text, "\u{a5}" | "\u{ffe5}") {
            self.terminal_send(b"\\");
            return;
        }
        let is_paste = text.chars().nth(1).is_some() || text.contains(['\n', '\r']);
        if is_paste {
            if text.contains(['\n', '\r']) {
                self.terminal_request_paste(text);
            } else {
                self.terminal_paste_now(text);
            }
        } else {
            self.terminal_send(text.as_bytes());
        }
    }

    /// `/terminal close`, same as the tab's close button (asks once while a command runs) and
    /// says what happened.
    pub(super) fn terminal_close_command(&mut self) {
        if !self.terminal_tab_open() {
            self.status = StatusMessage::error(crate::i18n::tr("state.msg.no_terminal_is_open"));
            return;
        }
        self.close_tab(crate::tabs::TERMINAL_TAB);
        if self.terms.term.session.is_none() && !self.terminal_tab_open() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.terminal_closed"));
        }
    }

    /// Resize the PTY to the drawn grid, pull its output, answer its requests (title,
    /// clipboard, theme colours, focus) and snapshot it about once a second. True when the
    /// frame changes.
    /// Raise the in-app and (when allowed) desktop notification for a terminal bell.
    fn record_terminal_bell(&mut self, detail: &str) {
        let session_id = self
            .active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        let cwd = self.ws.cwd.clone();
        let title = crate::i18n::tr("state.msg.terminal_bell_2");
        self.push_inbox(&title, detail, "bell", &session_id);
        self.push_toast(
            crate::notify::ToastKind::Test,
            &title,
            detail,
            &session_id,
            None,
        );
        let _ = self.dispatch_desktop("bell", &cwd, &title, detail, false);
    }

    /// Poll inactive terminal tabs once a second so an exited shell is still reaped without
    /// taking the emulator locks at the active-tab cadence.
    fn sync_inactive_terminal_tabs(&mut self, now: Instant) -> u32 {
        let mut bells = 0_u32;
        for tab in &mut self.terms.term.tabs {
            let due = tab
                .last_poll
                .is_none_or(|at| now.duration_since(at) >= Duration::from_secs(1));
            if !due {
                continue;
            }
            tab.last_poll = Some(now);
            if let Some(session) = tab.session.as_mut() {
                let _ = session.poll();
                bells = bells.saturating_add(session.take_bells());
            }
        }
        bells
    }

    /// Status line and bell record for a terminal bell.
    fn announce_terminal_bell(&mut self, focused: bool) {
        if !focused {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.terminal_bell"));
        }
        if !focused || !self.window_focused() {
            let detail = self
                .terminal_cwd_label()
                .map(|cwd| {
                    crate::i18n::tr_args(
                        "state.msg.bell_in_cwd",
                        &[(
                            "cwd",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&(cwd))),
                        )],
                    )
                })
                .unwrap_or_else(|| crate::i18n::tr("state.msg.bell_in_terminal"));
            self.record_terminal_bell(&detail);
        }
    }

    pub(super) fn poll_terminal_session(&mut self) -> bool {
        self.sync_terminal_pane();
        self.sync_parked_terminals();
        if self.terms.term.session.is_none()
            && self.terms.term.tabs.is_empty()
            && self.terms.term.restored.is_none()
            && self.terms.term.group != PRIMARY_GROUP
        {
            return false;
        }
        // Inactive terminal tabs still need polling so an exited shell is reaped and its screen
        // refresh/exit state is kept current without a visible frame.
        let mut bells = self.sync_inactive_terminal_tabs(Instant::now());
        if self.terms.term.session.is_none() {
            return false;
        }
        if self
            .terms
            .term
            .mobile_viewport
            .is_some_and(|fit| fit.restore_at.is_some_and(|at| Instant::now() >= at))
        {
            self.restore_mobile_viewport();
        }
        let mut changed = false;
        if self
            .terms
            .term
            .bell_flash
            .is_some_and(|at| at.elapsed() >= BELL_FLASH)
        {
            self.terms.term.bell_flash = None;
            changed = true;
        }
        let (rows, cols) = self.terminal_grid_size();
        if let (Some(grid), Some(terminal)) = (
            self.reported_terminal_grid(),
            self.terms.term.session.as_mut(),
        ) {
            terminal.set_cell_pixels(grid.cell_w, grid.row_h);
        }
        if self.terms.term.grid != (rows, cols) {
            self.terms.term.grid = (rows, cols);
            if let Some(terminal) = self.terms.term.session.as_mut() {
                terminal.resize(rows, cols);
            }
            self.terms.term.dirty = true;
            changed = true;
        }
        let colors = self.terminal_colors();
        let defaults = lumen_terminal::terminal::DefaultColors {
            foreground: colors.foreground,
            background: colors.background,
        };
        let mut output = false;
        let focused = self.terminal_input_active();
        let sync_focus = self.terms.term.focus_reported != Some(focused);
        self.terms.term.focus_reported = Some(focused);
        let allow_osc52 = self.pane_prefs().terminal_allow_osc52;
        let render = {
            let prefs = self.pane_prefs();
            lumen_terminal::terminal::RenderOptions {
                bold_bright: prefs.terminal_bold_bright,
                // Automatic keeps text readable (3:1); Custom asks for AA body text (4.5:1).
                min_contrast: match prefs.terminal_contrast {
                    0 => 3.0,
                    2 => 4.5,
                    _ => 0.0,
                },
            }
        };
        if let Some(terminal) = self.terms.term.session.as_mut() {
            terminal.set_render_options(render);
            terminal.set_default_colors(defaults);
            terminal.set_colors(colors);
            if sync_focus {
                terminal.report_focus(focused);
            }
            if terminal.poll() {
                changed = true;
                self.terms.term.dirty = true;
                output = true;
            }
            for text in terminal.take_clipboard() {
                // A program asked to copy (OSC 52): it may fill the clipboard, never read it.
                if allow_osc52 && self.host.clipboard.set_text(&text) {
                    self.status = StatusMessage::success(crate::i18n::tr_args(
                        "a11y_i18n.plural.state.msg.copied_arg0_characters_from_the_terminal",
                        &[(
                            "arg0",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(
                                &(text.chars().count()),
                            )),
                        )],
                    ));
                }
            }
            bells = bells.saturating_add(terminal.take_bells());
        }
        if bells > 0 {
            self.terms.term.bell_flash = Some(Instant::now());
            self.terms.term.bell_serial = self.terms.term.bell_serial.wrapping_add(1);
            changed = true;
            self.terms.term.dirty = true;
            self.announce_terminal_bell(focused);
        }
        if changed {
            self.refresh_search_on_output();
        }
        changed |= self.poll_terminal_cwd(output);
        changed |= self.terminal_autoscroll_tick();
        let now = now_secs();
        let quiet = self
            .terms
            .term
            .session
            .as_ref()
            .is_some_and(|terminal| terminal.quiet_for() >= Duration::from_secs(1));
        if self.terms.term.dirty && quiet && now.saturating_sub(self.terms.term.last_save) >= 5 {
            self.persist_terminal_snapshot(rows, cols, now);
        }
        changed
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

/// `text` without the leading whitespace every non-blank line shares.
pub(crate) fn trim_shared_indent(text: &str) -> String {
    let indent = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start().len())
        .min()
        .unwrap_or(0);
    if indent == 0 {
        return text.to_owned();
    }
    let mut out: Vec<&str> = Vec::new();
    for line in text.split('\n') {
        let take = line.len().min(indent);
        out.push(
            if line.is_char_boundary(take) && line[..take].chars().all(char::is_whitespace) {
                &line[take..]
            } else {
                line.trim_start()
            },
        );
    }
    out.join("\n")
}

/// The stored terminal of `workspace`, with its restore state resolved (see
/// [`lumen_terminal::terminal_store::restore_all`]). Reads and rewrites the store and probes a
/// daemon socket, so it only runs on a worker.
pub(crate) fn restore_first_snapshot(
    data_dir: &Path,
    workspace: &Path,
) -> Option<lumen_terminal::terminal_store::TerminalSnapshot> {
    let mut snapshots = lumen_terminal::terminal_store::restore_all(data_dir);
    let prefix = persist::workspace_prefix(workspace);
    let main = format!("{prefix}-main");
    let root = crate::persist::ws_key(workspace);
    let at = snapshots
        .iter()
        .position(|snapshot| snapshot.tab_id == main)
        .or_else(|| {
            snapshots
                .iter()
                .position(|snapshot| snapshot.tab_id.starts_with(&prefix))
        })
        // Written before keys carried the workspace: the recorded folder decides.
        .or_else(|| {
            snapshots.iter().position(|snapshot| {
                persist::is_legacy_key(&snapshot.tab_id)
                    && crate::persist::ws_key(Path::new(&snapshot.cwd)) == root
            })
        })?;
    Some(snapshots.swap_remove(at))
}

/// One terminal tab that is not currently active: its shell and per-session state.
#[derive(Default)]
pub(crate) struct TerminalTabState {
    pub(crate) session: Option<TerminalSession>,
    grid: (u16, u16),
    pub(crate) title: Option<String>,
    remote: Option<RemoteTerminal>,
    cwd: cwd::TerminalCwd,
    restored: Option<lumen_terminal::terminal_store::TerminalSnapshot>,
    last_save: u64,
    dirty: bool,
    /// Last time this inactive tab's PTY was polled (throttled to 1 s).
    last_poll: Option<Instant>,
    /// The agent this tab runs, remembered for hibernation.
    pub(crate) agent: Option<crate::agent_hibernate::TabAgent>,
    /// The worktree whose run script this tab's process is.
    pub(crate) run_of: Option<String>,
}

/// What the terminal toolbar strip reads for one terminal tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalTabInfo {
    pub title: String,
    pub active: bool,
    pub exited: bool,
}

/// Active phone-fitted terminal geometry, held across desktop resizes until released/restored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MobileViewport {
    cols: u16,
    rows: u16,
    restore_at: Option<Instant>,
}

/// The embedded terminal session and its snapshot bookkeeping.
pub(crate) struct TerminalState {
    /// Dock group this terminal state belongs to (`PRIMARY_GROUP` for the centre pane).
    pub(crate) group: u32,
    /// The shell being opened should join a detached daemon session when there is one.
    #[cfg_attr(not(unix), allow(dead_code, reason = "not used on this platform"))]
    pub(super) joining: bool,
    pub(crate) session: Option<TerminalSession>,
    /// Inactive terminal tabs (the active one lives in the fields below so the rest of the
    /// state keeps addressing `self.terms.term.session`), in strip order without the active slot.
    pub(crate) tabs: Vec<TerminalTabState>,
    /// Position of the active terminal tab among `tabs.len() + 1` tabs.
    pub(crate) tab_index: usize,
    /// Where the view drew the grid this frame (pointer mapping and PTY size).
    pub(crate) grid_report: Cell<Option<TerminalGrid>>,
    pub(crate) pointer: pointer::TerminalPointer,
    pub(crate) search: search::TerminalSearch,
    /// Command history picker (OSC 133 finished commands of this session).
    pub(crate) history: history::TerminalHistoryPicker,
    /// Inline title rename field.
    pub(crate) rename: rename::TerminalRename,
    /// Multi-line paste waiting for confirmation.
    pub(crate) paste_prompt: Option<paste::PendingPaste>,
    /// This pane is selected for broadcast input from other selected terminal panes.
    pub(crate) broadcast: bool,
    /// When the last bell rang, for the visual flash.
    pub(crate) bell_flash: Option<Instant>,
    /// Serial of the last bell, so the view restarts its rim flash on a repeated bell.
    pub(crate) bell_serial: u64,
    /// Directory of the shell (reported or looked up).
    pub(crate) cwd: cwd::TerminalCwd,
    /// Name the user gave the terminal tab (`/terminal rename`).
    pub(crate) title: Option<String>,
    /// The SSH host the active tab was started on, `None` for a local shell.
    pub(crate) remote: Option<RemoteTerminal>,
    /// The link under the pointer where the context menu opened.
    pub(crate) context_link: Option<String>,
    /// The link under the pointer (drawn underlined).
    pub(crate) hover: Option<TerminalLink>,
    /// Whether the last poll reported the terminal as focused (DECSET 1004).
    pub(crate) focus_reported: Option<bool>,
    /// Opens a clicked web link; tests swap in a recorder.
    pub(crate) link_opener: fn(&str) -> bool,
    /// IME composition shown at the cursor until it commits.
    pub(crate) preedit: String,
    pub(crate) close_armed: Option<Instant>,
    /// Scrollback of the last session, shown until a shell starts. Set from `tick` when the
    /// restore job finishes.
    pub(crate) restored: Option<lumen_terminal::terminal_store::TerminalSnapshot>,
    /// Restore running off the UI thread; its result is dropped when a shell starts first.
    pub(crate) restore_job: Option<Job<Option<lumen_terminal::terminal_store::TerminalSnapshot>>>,
    /// Snapshot write running off the UI thread; `dirty` clears when it reports success.
    pub(crate) snapshot_job: Option<Job<bool>>,
    /// What the restore job runs (replaced by tests with a gated worker).
    pub(crate) restorer:
        fn(&Path, &Path) -> Option<lumen_terminal::terminal_store::TerminalSnapshot>,
    pub(crate) last_save: u64,
    pub(crate) store_cache: Option<lumen_terminal::terminal_store::TerminalStore>,
    pub(crate) dirty: bool,
    pub(crate) grid: (u16, u16),
    /// Recent pasted images shown as chips above the terminal (max 4).
    pub(crate) recent_images: Vec<images::TerminalImageChip>,
    /// The agent the active tab runs, remembered for hibernation.
    pub(crate) agent: Option<crate::agent_hibernate::TabAgent>,
    /// The worktree whose run script the active tab's process is.
    pub(crate) run_of: Option<String>,
    pub(crate) mobile_viewport: Option<MobileViewport>,
    /// Desktop grid captured when the first mobile lease began (headless restore has no pane report).
    pub(crate) mobile_previous_grid: Option<(u16, u16)>,
    /// This pane's own font size in px (zoom keys); `None` follows the Settings size. Not saved.
    pub(crate) font_zoom: Option<f32>,
}

impl Default for TerminalState {
    fn default() -> Self {
        Self {
            joining: false,
            group: PRIMARY_GROUP,
            session: None,
            tabs: Vec::new(),
            tab_index: 0,
            grid_report: TerminalState::new_grid_report(),
            pointer: pointer::TerminalPointer::default(),
            search: search::TerminalSearch::default(),
            history: history::TerminalHistoryPicker::default(),
            rename: rename::TerminalRename::default(),
            paste_prompt: None,
            broadcast: false,
            bell_flash: None,
            bell_serial: 0,
            cwd: cwd::TerminalCwd::default(),
            title: None,
            remote: None,
            context_link: None,
            hover: None,
            focus_reported: None,
            link_opener: crate::os::open_in_browser,
            preedit: String::new(),
            close_armed: None,
            restored: None,
            restore_job: None,
            snapshot_job: None,
            restorer: restore_first_snapshot,
            last_save: 0,
            store_cache: None,
            dirty: false,
            grid: (0, 0),
            recent_images: Vec::new(),
            agent: None,
            run_of: None,
            mobile_viewport: None,
            mobile_previous_grid: None,
            font_zoom: None,
        }
    }
}

impl TerminalState {
    /// Stop every shell owned by this pane and drop its tabs.
    pub(crate) fn shutdown(&mut self) {
        if let Some(mut session) = self.session.take() {
            session.kill();
        }
        for tab in self.tabs.drain(..) {
            if let Some(mut session) = tab.session {
                session.kill();
            }
        }
        self.tab_index = 0;
        self.title = None;
        self.remote = None;
        self.cwd = Default::default();
        self.restored = None;
        self.restore_job = None;
        self.snapshot_job = None;
        self.dirty = false;
        self.broadcast = false;
        self.paste_prompt = None;
        self.history = Default::default();
        self.rename.reset();
        self.bell_flash = None;
        self.mobile_viewport = None;
        self.mobile_previous_grid = None;
    }

    /// A shell owns the screen (or the terminal closed): drop the restored scrollback and any
    /// restore still running.
    pub(crate) fn forget_restored(&mut self) {
        self.restored = None;
        self.restore_job = None;
    }

    /// Tabs in the strip, including the active one.
    pub(crate) fn tab_count(&self) -> usize {
        if self.session.is_some() || self.restored.is_some() || !self.tabs.is_empty() {
            self.tabs.len() + 1
        } else {
            0
        }
    }

    /// Index of the active tab within `0..tab_count()`.
    pub(crate) fn active_tab_index(&self) -> usize {
        self.tab_index.min(self.tab_count().saturating_sub(1))
    }

    /// Take over the tabs of `other`, keeping the tab shown here in front.
    pub(crate) fn absorb(&mut self, mut other: TerminalState) {
        if self.tab_count() == 0 {
            other.group = self.group;
            *self = other;
            return;
        }
        if other.session.is_some() || other.restored.is_some() {
            self.tabs.push(other.stash_active());
        }
        self.tabs.append(&mut other.tabs);
    }

    /// Move the active session into a stashed tab.
    pub(crate) fn stash_active(&mut self) -> TerminalTabState {
        TerminalTabState {
            session: self.session.take(),
            grid: self.grid,
            title: self.title.take(),
            remote: self.remote.take(),
            cwd: std::mem::take(&mut self.cwd),
            restored: self.restored.take(),
            last_save: self.last_save,
            dirty: self.dirty,
            last_poll: None,
            agent: self.agent.take(),
            run_of: self.run_of.take(),
        }
    }

    /// Make `tab` the active session.
    /// The terminal of agent run `id`, in whichever tab of this pane holds it.
    pub(crate) fn agent_session_mut(&mut self, id: u64) -> Option<&mut TerminalSession> {
        if self.agent.as_ref().is_some_and(|agent| agent.id == id) {
            return self.session.as_mut();
        }
        self.tabs
            .iter_mut()
            .find(|tab| tab.agent.as_ref().is_some_and(|agent| agent.id == id))
            .and_then(|tab| tab.session.as_mut())
    }

    /// Put the active tab at the end of the strip and show the stashed tab `index` again.
    pub(crate) fn show_stashed_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        let target = self.tabs.remove(index);
        let added = self.stash_active();
        self.tabs.push(added);
        self.load_tab(target);
        self.tab_index = index;
    }

    pub(crate) fn load_tab(&mut self, tab: TerminalTabState) {
        self.session = tab.session;
        self.grid = tab.grid;
        self.title = tab.title;
        self.remote = tab.remote;
        self.cwd = tab.cwd;
        self.restored = tab.restored;
        self.last_save = tab.last_save;
        self.dirty = tab.dirty;
        self.agent = tab.agent;
        self.run_of = tab.run_of;
    }
}

/// Title shown on a terminal tab: the custom name, else the program's OSC title, else Terminal N.
fn tab_title(custom: Option<String>, shell: Option<String>, index: usize, total: usize) -> String {
    custom.or(shell).unwrap_or_else(|| {
        if total > 1 {
            format!("Terminal {}", index + 1)
        } else {
            "Terminal".to_owned()
        }
    })
}

impl State {
    /// Show a stopped terminal's saved screen, with the name of the host it ran on.
    pub(super) fn show_restored(
        &mut self,
        snapshot: lumen_terminal::terminal_store::TerminalSnapshot,
    ) {
        self.terms.term.remote.clone_from(&snapshot.remote);
        if let Some(remote) = &snapshot.remote {
            self.terms.term.title = Some(self.remote_terminal_title(remote));
        }
        if let Some(agent) = &snapshot.agent {
            // Its process ended with the last run: nothing is working any more.
            self.fleet.agent_status.store.clear_pane(&agent.pane_key);
            self.terms.term.title = self.agent_cli(&agent.id).map(|cli| cli.name.to_owned());
        }
        self.terms.term.restored = Some(snapshot);
    }

    /// The host behind the active terminal tab. A tab rejoined from the daemon is looked up by
    /// its session key.
    pub(crate) fn terminal_remote(&self) -> Option<RemoteTerminal> {
        self.terms.term.remote.clone().or_else(|| {
            let key = self.terms.term.session.as_ref()?.persistent_key()?;
            self.terms
                .term
                .store_cache
                .as_ref()?
                .remote_sessions
                .get(key)
                .cloned()
        })
    }

    /// Before text meant for this computer is typed: leave a remote tab for a new local one.
    pub(crate) fn terminal_leave_remote(&mut self) {
        self.sync_terminal_pane();
        if self.terminal_remote().is_some() {
            self.terminal_new_tab();
        }
    }

    /// Start restoring the last terminal's scrollback unless a shell, a restored screen or a
    /// restore already exists.
    pub(super) fn start_terminal_restore(&mut self) {
        if self.host.headless
            || self.terms.term.session.is_some()
            || self.terms.term.restored.is_some()
            || self.terms.term.restore_job.is_some()
        {
            return;
        }
        let restorer = self.terms.term.restorer;
        let data_dir = self.host.data_dir.clone();
        let workspace = self.ws.cwd.clone();
        self.terms.term.restore_job = Some(Job::spawn(move || restorer(&data_dir, &workspace)));
    }

    /// Apply a finished restore or snapshot write. True when the screen changed.
    pub(super) fn poll_terminal_restore(&mut self) -> bool {
        self.poll_snapshot_save();
        let Some(job) = self.terms.term.restore_job.as_ref() else {
            return false;
        };
        match job.poll() {
            JobPoll::Pending => false,
            JobPoll::Lost => {
                self.terms.term.restore_job = None;
                false
            }
            JobPoll::Done(snapshot) => {
                self.terms.term.restore_job = None;
                if self.terms.term.session.is_some() || self.terms.term.restored.is_some() {
                    return false;
                }
                if let Some(snapshot) = &snapshot
                    && self.reattach_restored(snapshot)
                {
                    return true;
                }
                let Some(snapshot) = snapshot else {
                    return false;
                };
                self.show_restored(snapshot);
                true
            }
        }
    }

    /// Clear `dirty` once the background snapshot write reports success.
    pub(super) fn poll_snapshot_save(&mut self) {
        let Some(job) = self.terms.term.snapshot_job.as_ref() else {
            return;
        };
        match job.poll() {
            JobPoll::Pending => {}
            JobPoll::Done(saved) => {
                self.terms.term.snapshot_job = None;
                if saved {
                    self.terms.term.dirty = false;
                }
            }
            JobPoll::Lost => {
                self.terms.term.snapshot_job = None;
            }
        }
    }
}
