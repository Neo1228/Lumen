//! Keeps terminals in the terminal daemon (see [`lumen_terminal::daemon`]), so their shells and
//! agent CLIs outlive the app and are joined again by the next run. A session key names the
//! workspace and the pane; further tabs of a pane add a suffix. Headless runs and non-unix
//! builds stay local.

use std::path::Path;

use lumen_core::dock::PRIMARY_GROUP;
use lumen_core::hash::fnv1a64;
use lumen_terminal::daemon::{PersistTarget, Program};
use lumen_terminal::terminal::{TerminalConfig, TerminalSession};

use super::{TerminalState, TerminalTabState};
use crate::State;

/// Start of every session key of `workspace`.
pub(super) fn workspace_prefix(workspace: &Path) -> String {
    let hash = fnv1a64(crate::persist::ws_key(workspace).as_bytes());
    format!("{hash:016x}")
}

/// A key written before keys carried the workspace.
pub(super) fn is_legacy_key(key: &str) -> bool {
    key == "main" || key.starts_with("pane-")
}

/// Whether `key` is `base` or one of its further tabs.
fn belongs_to(key: &str, base: &str) -> bool {
    key.strip_prefix(base)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

impl TerminalState {
    /// Whether a tab of this pane shows the daemon session `key`.
    fn holds(&self, key: &str) -> bool {
        self.session
            .iter()
            .chain(self.tabs.iter().filter_map(|tab| tab.session.as_ref()))
            .any(|session| session.persistent_key() == Some(key))
    }
}

impl State {
    fn pane_name(&self) -> String {
        if self.term.group == PRIMARY_GROUP {
            "main".to_owned()
        } else {
            format!("pane-{}", self.term.group)
        }
    }

    /// Daemon and store key of the current pane.
    pub(super) fn pane_session_key(&self) -> String {
        format!("{}-{}", workspace_prefix(&self.cwd), self.pane_name())
    }

    fn holds_key(&self, key: &str) -> bool {
        self.term.holds(key)
            || self.term_panes.values().any(|pane| pane.holds(key))
            || self
                .parked_terminals
                .workspaces
                .values()
                .flat_map(std::collections::BTreeMap::values)
                .any(|pane| pane.holds(key))
    }

    fn daemon_target(&self, key: String, replace: bool) -> PersistTarget {
        PersistTarget {
            data_dir: self.data_dir.clone(),
            key,
            launch: None,
            replace,
        }
    }

    fn daemon_allowed(&self) -> bool {
        cfg!(unix) && !self.headless && !crate::platform::launched_headless()
    }

    /// Where a new shell of the current pane lives in the daemon, `None` to start it locally.
    /// `replacing` lets it take over the key of the tab it is about to replace.
    fn persist_target(&self, replacing: bool) -> Option<PersistTarget> {
        if !self.daemon_allowed() {
            return None;
        }
        if replacing
            && let Some(key) = self
                .term
                .session
                .as_ref()
                .and_then(TerminalSession::persistent_key)
        {
            return Some(self.daemon_target(key.to_owned(), true));
        }
        let base = self.pane_session_key();
        // Spawning over a detached live session would end a shell of an earlier run.
        let running = lumen_terminal::daemon::status(&self.data_dir).is_ok_and(|report| {
            report
                .sessions
                .iter()
                .any(|info| info.key == base && !info.exited)
        });
        if !running && !self.holds_key(&base) {
            return Some(self.daemon_target(base, false));
        }
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        Some(self.daemon_target(format!("{base}.{unique:024x}"), false))
    }

    /// Start the user's shell, in the daemon when the pane's key is free.
    pub(crate) fn spawn_shell_session(
        &self,
        cwd: &Path,
        size: (u16, u16),
        env: &[(&str, &str)],
        config: TerminalConfig,
    ) -> Result<TerminalSession, String> {
        match self.persist_target(false) {
            Some(target) => {
                TerminalSession::spawn_shell_persistent(&target, cwd, size, env, config)
            }
            None if env.is_empty() => {
                TerminalSession::spawn_shell_with(cwd, size.0, size.1, config)
            }
            None => TerminalSession::spawn_shell_with_env_config(cwd, size.0, size.1, env, config),
        }
    }

    /// Start `run`, in the daemon when the pane's key is free or `replacing` the tab holding it.
    pub(crate) fn spawn_program_session(
        &self,
        run: &Program<'_>,
        replacing: bool,
        config: TerminalConfig,
    ) -> Result<TerminalSession, String> {
        match self.persist_target(replacing) {
            Some(target) => TerminalSession::spawn_persistent(&target, run, config),
            None => TerminalSession::spawn_with_env_config(
                run.cwd,
                run.program,
                run.args,
                run.env,
                run.rows,
                run.cols,
                config,
            ),
        }
    }

    /// Daemon sessions of the current pane nobody is attached to, first tab first.
    fn detached_pane_keys(&self) -> Vec<String> {
        if !self.daemon_allowed() {
            return Vec::new();
        }
        let Ok(report) = lumen_terminal::daemon::status(&self.data_dir) else {
            return Vec::new();
        };
        let free = |key: &str| {
            report
                .sessions
                .iter()
                .any(|info| info.key == key && !info.attached && !info.exited)
                && !self.holds_key(key)
        };
        let base = self.pane_session_key();
        // The report is sorted by key: the base key first, further tabs in creation order.
        let keys: Vec<String> = report
            .sessions
            .iter()
            .filter(|info| belongs_to(&info.key, &base) && free(&info.key))
            .map(|info| info.key.clone())
            .collect();
        if !keys.is_empty() {
            return keys;
        }
        // A session from before keys carried the workspace joins only where it was recorded.
        let legacy = self.pane_name();
        let workspace = crate::persist::ws_key(&self.cwd);
        let here = free(&legacy)
            && lumen_terminal::terminal_store::restore_all(&self.data_dir)
                .iter()
                .any(|snapshot| {
                    snapshot.tab_id == legacy
                        && crate::persist::ws_key(Path::new(&snapshot.cwd)) == workspace
                });
        if here { vec![legacy] } else { Vec::new() }
    }

    /// Join the daemon sessions of the current pane. The first is returned for the active tab;
    /// the others become background tabs when the pane has none.
    fn attach_pane_session(&mut self, rows: u16, cols: u16) -> Option<TerminalSession> {
        let config = self.settings_ui.prefs().terminal_config();
        let mut joined = self.detached_pane_keys().into_iter().filter_map(|key| {
            let target = self.daemon_target(key, false);
            TerminalSession::attach_persistent(&target, (rows, cols), config).ok()
        });
        let first = joined.next()?;
        let rest: Vec<TerminalSession> = joined.collect();
        if self.term.tabs.is_empty() {
            self.term.tab_index = 0;
            self.term
                .tabs
                .extend(rest.into_iter().map(|session| TerminalTabState {
                    session: Some(session),
                    ..TerminalTabState::default()
                }));
        }
        Some(first)
    }

    /// The pane's surviving daemon session, else a new shell.
    pub(super) fn open_configured_shell(
        &mut self,
        rows: u16,
        cols: u16,
    ) -> Result<TerminalSession, String> {
        if let Some(session) = self.attach_pane_session(rows, cols) {
            let key = self.terminal_pane_key();
            let cwd = self.cwd.clone();
            self.agent_status.note_pane_workspace(&key, &cwd);
            return Ok(session);
        }
        self.spawn_configured_shell(rows, cols)
    }

    /// A restored screen of a daemon session turns back into the live terminal. Only while a
    /// terminal tab shows it: a session without one is released (and its shell stopped) by
    /// the next tab close.
    pub(super) fn reattach_restored(
        &mut self,
        snapshot: &lumen_terminal::terminal_store::TerminalSnapshot,
    ) -> bool {
        let ours = belongs_to(&snapshot.tab_id, &self.pane_session_key())
            || snapshot.tab_id == self.pane_name();
        if !ours || !self.terminal_tab_open() {
            return false;
        }
        let (rows, cols) = self.terminal_grid_size();
        let Some(session) = self.attach_pane_session(rows, cols) else {
            return false;
        };
        self.term.session = Some(session);
        self.term.restored = None;
        self.term.grid = (rows, cols);
        self.term.dirty = true;
        true
    }
}
