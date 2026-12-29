//! Terminals of workspaces that are not shown. Switching workspace parks the pane states here
//! so shells and agents keep running; switching back restores them. They stop only when their
//! tab is closed or their worktree is removed.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use lumen_terminal::terminal::TerminalSession;

use super::TerminalState;
use crate::State;
use crate::persist::ws_key;
use crate::status::StatusMessage;

/// How often parked shells are drained and reaped.
const POLL_EVERY: Duration = Duration::from_secs(1);

/// Parked pane states by workspace, then dock group.
#[derive(Default)]
pub(crate) struct ParkedTerminals {
    pub(crate) workspaces: BTreeMap<String, BTreeMap<u32, TerminalState>>,
    last_poll: Option<Instant>,
}

impl TerminalState {
    pub(super) fn sessions(&self) -> impl Iterator<Item = &TerminalSession> {
        self.session
            .iter()
            .chain(self.tabs.iter().filter_map(|tab| tab.session.as_ref()))
    }

    fn is_busy(&self) -> bool {
        self.sessions().any(TerminalSession::foreground_busy)
    }
}

impl State {
    /// Set the docked terminals of the workspace `previous` aside. An open floating panel owns
    /// `term` and switches itself.
    pub(crate) fn park_terminals(&mut self, previous: &Path) {
        let mut panes = std::mem::take(&mut self.terms.term_panes);
        if !self.terms.floating.open {
            let mut term = std::mem::take(&mut self.terms.term);
            term.restore_job = None;
            term.snapshot_job = None;
            panes.insert(term.group, term);
        }
        panes.retain(|_, pane| pane.session.is_some() || !pane.tabs.is_empty());
        for pane in panes.values_mut() {
            pane.grid_report.set(None);
            pane.close_armed = None;
            pane.restored = None;
        }
        if !panes.is_empty() {
            self.terms
                .parked_terminals
                .workspaces
                .insert(ws_key(previous), panes);
        }
    }

    /// Bring back the terminals of the workspace just entered, after its layout was restored.
    /// A visible terminal with nothing parked joins or starts a shell.
    pub(crate) fn unpark_terminals(&mut self) {
        let mut panes = self
            .terms
            .parked_terminals
            .workspaces
            .remove(&ws_key(&self.ws.cwd))
            .unwrap_or_default();
        for pane in panes.values_mut() {
            // Forces a resize and a redraw on the next poll.
            pane.grid = (0, 0);
            pane.dirty = true;
        }
        if self.terms.floating.open {
            self.terms.term_panes = panes;
            return;
        }
        let group = self.active_terminal_group();
        if let Some(term) = panes.remove(&group) {
            self.terms.term = term;
        }
        self.terms.term.group = group;
        self.terms.term_panes = panes;
        self.adopt_orphan_terminal_panes();
        if self.terms.term.session.is_none()
            && self.terms.term.tabs.is_empty()
            && (self.center_tab() == crate::types::CenterTab::Terminal
                || self.terminal_split_active())
        {
            self.spawn_terminal_session();
        }
    }

    /// Move the tabs of panes this layout does not show (a background launch, a split that is
    /// gone) into the shown pane, so their shells stay reachable.
    pub(super) fn adopt_orphan_terminal_panes(&mut self) {
        let orphans: Vec<u32> = self
            .terms
            .term_panes
            .keys()
            .copied()
            .filter(|group| !self.group_has_terminal_tab(*group))
            .collect();
        for group in orphans {
            if let Some(pane) = self.terms.term_panes.remove(&group) {
                self.terms.term.absorb(pane);
            }
        }
    }

    /// Drain output and reap exits of parked shells, at most once a second.
    pub(crate) fn sync_parked_terminals(&mut self) {
        let now = Instant::now();
        if self.terms.parked_terminals.workspaces.is_empty()
            || self
                .terms
                .parked_terminals
                .last_poll
                .is_some_and(|at| now.duration_since(at) < POLL_EVERY)
        {
            return;
        }
        self.terms.parked_terminals.last_poll = Some(now);
        let mut events = Vec::new();
        for panes in self.terms.parked_terminals.workspaces.values_mut() {
            for (group, pane) in panes.iter_mut() {
                let active = pane
                    .session
                    .iter_mut()
                    .map(|session| (session, pane.agent.as_ref()));
                let stashed = pane.tabs.iter_mut().filter_map(|tab| {
                    let agent = tab.agent.as_ref();
                    tab.session.as_mut().map(|session| (session, agent))
                });
                for (session, agent) in active.chain(stashed) {
                    let _ = session.poll();
                    let _ = session.take_bells();
                    let _ = session.take_clipboard();
                    let found = session.take_program_status();
                    if found.is_empty() {
                        continue;
                    }
                    let key = agent
                        .map_or_else(|| format!("pane:{group}"), |agent| agent.pane_key.clone());
                    events.extend(found.into_iter().map(|event| (key.clone(), event)));
                }
            }
        }
        let now_ms = crate::agent_status::real_now_ms();
        for (key, event) in events {
            self.fleet
                .agent_status
                .store
                .apply_program_status(&key, event, now_ms);
        }
    }

    /// Commands that quitting would end: busy shells, in any pane or workspace, that no
    /// terminal daemon keeps.
    pub(crate) fn terminals_lost_on_quit(&self) -> usize {
        std::iter::once(&self.terms.term)
            .chain(self.terms.term_panes.values())
            .chain(
                self.terms
                    .parked_terminals
                    .workspaces
                    .values()
                    .flat_map(BTreeMap::values),
            )
            .chain(self.terms.floating.sessions.values().map(|ws| &ws.terminal))
            .flat_map(TerminalState::sessions)
            .filter(|session| session.persistent_key().is_none() && session.foreground_busy())
            .count()
    }

    /// Whether a shell kept for `path` or a folder below it runs a command.
    pub(crate) fn workspace_terminals_busy(&self, path: &Path) -> bool {
        let root = ws_key(path);
        let inside = |key: &String| Path::new(key).starts_with(&root);
        self.terms
            .parked_terminals
            .workspaces
            .iter()
            .filter(|(key, _)| inside(key))
            .flat_map(|(_, panes)| panes.values())
            .chain(
                self.terms
                    .floating
                    .sessions
                    .iter()
                    .filter(|(key, _)| inside(key))
                    .map(|(_, ws)| &ws.terminal),
            )
            .any(TerminalState::is_busy)
    }

    /// A removal that would stop a running command waits for a second request, like closing
    /// its tab. True when it must wait (the status line says why).
    pub(crate) fn confirm_busy_removal(&mut self, rows: &[String]) -> bool {
        let busy = rows
            .iter()
            .any(|row| self.workspace_terminals_busy(Path::new(row)));
        let wait = self.confirm_terminal_close(busy);
        if wait {
            self.status =
                StatusMessage::info(crate::i18n::tr("terminal_browser.removal.busy_terminal"));
        }
        wait
    }

    /// Stop every shell kept for `root` (a [`ws_key`] taken before the folder was removed).
    pub(crate) fn drop_workspace_terminals(&mut self, root: &str) {
        self.end_detached_shells(root);
        let outside = |key: &String| !Path::new(key).starts_with(root);
        self.terms.parked_terminals.workspaces.retain(|key, panes| {
            let keep = outside(key);
            if !keep {
                panes.values_mut().for_each(TerminalState::shutdown);
            }
            keep
        });
        self.terms.floating.sessions.retain(|key, ws| {
            let keep = outside(key);
            if !keep {
                ws.terminal.shutdown();
            }
            keep
        });
    }

    /// Shells of an earlier run are only known to the daemon; end those of a removed folder too.
    /// Runs on its own thread: the daemon can take seconds to answer.
    fn end_detached_shells(&self, root: &str) {
        #[cfg(any(unix, windows))]
        if !self.host.headless && lumen_terminal::daemon::available(&self.host.data_dir) {
            let data_dir = self.host.data_dir.clone();
            let prefix = super::persist::workspace_prefix(Path::new(root));
            std::thread::spawn(crate::i18n::inherit(move || {
                let Ok(report) = lumen_terminal::daemon::status(&data_dir) else {
                    return;
                };
                for info in report.sessions {
                    if info.key.starts_with(&prefix) {
                        let _ = lumen_terminal::daemon::kill_session(&data_dir, &info.key);
                    }
                }
            }));
        }
        #[cfg(not(any(unix, windows)))]
        let _ = root;
    }
}
