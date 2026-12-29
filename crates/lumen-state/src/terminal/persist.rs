//! Keeps terminals in the terminal daemon (see [`lumen_terminal::daemon`]), so their shells and
//! agent CLIs outlive the app and are joined again by the next run. A session key names the
//! workspace and the pane; further tabs of a pane add a suffix. Headless runs and non-unix
//! builds stay local.

use std::path::Path;

use lumen_core::dock::PRIMARY_GROUP;
use lumen_core::hash::fnv1a64;
use lumen_terminal::daemon::Program;
#[cfg(any(unix, windows))]
use lumen_terminal::terminal::deferred::{DeferredOpen, DeferredRun};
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
    #[cfg(any(unix, windows))]
    fn holds(&self, key: &str) -> bool {
        self.session
            .iter()
            .chain(self.tabs.iter().filter_map(|tab| tab.session.as_ref()))
            .any(|session| session.persistent_key() == Some(key))
    }
}

impl State {
    fn pane_name(&self) -> String {
        if self.terms.term.group == PRIMARY_GROUP {
            "main".to_owned()
        } else {
            format!("pane-{}", self.terms.term.group)
        }
    }

    /// Daemon and store key of the current pane.
    pub(super) fn pane_session_key(&self) -> String {
        format!("{}-{}", workspace_prefix(&self.ws.cwd), self.pane_name())
    }

    /// The host session of every remote tab with a running connection, once per tab.
    pub(crate) fn open_remote_shells(&self) -> Vec<String> {
        let panes = std::iter::once(&self.terms.term)
            .chain(self.terms.term_panes.values())
            .chain(
                self.terms
                    .parked_terminals
                    .workspaces
                    .values()
                    .flat_map(std::collections::BTreeMap::values),
            );
        panes
            .flat_map(|pane| {
                std::iter::once((pane.session.as_ref(), pane.remote.as_ref())).chain(
                    pane.tabs
                        .iter()
                        .map(|tab| (tab.session.as_ref(), tab.remote.as_ref())),
                )
            })
            .filter_map(|(session, remote)| {
                let session = session?;
                // A tab joined from the daemon is looked up by its key.
                let remote = remote.or_else(|| {
                    self.terms
                        .term
                        .store_cache
                        .as_ref()?
                        .remote_sessions
                        .get(session.persistent_key()?)
                })?;
                remote.session.clone()
            })
            .collect()
    }

    #[cfg(any(unix, windows))]
    fn holds_key(&self, key: &str) -> bool {
        self.terms.term.holds(key)
            || self.terms.term_panes.values().any(|pane| pane.holds(key))
            || self
                .terms
                .parked_terminals
                .workspaces
                .values()
                .flat_map(std::collections::BTreeMap::values)
                .any(|pane| pane.holds(key))
    }

    pub(crate) fn daemon_allowed(&self) -> bool {
        cfg!(any(unix, windows))
            && !self.host.headless
            && !crate::platform::launched_headless()
            && lumen_terminal::daemon::available(&self.host.data_dir)
    }

    /// What a new or joined shell of the current pane asks of the daemon, `None` to run it
    /// locally. Nothing here talks to the daemon: the session does that on its own thread.
    /// `replacing` lets it take over the key of the tab it is about to replace.
    #[cfg(any(unix, windows))]
    fn persist_plan(&self, replacing: bool, run: Option<DeferredRun>) -> Option<DeferredOpen> {
        if !self.daemon_allowed() {
            return None;
        }
        let base = self.pane_session_key();
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        let unique = format!("{unique:024x}");
        let replaced = replacing
            .then(|| {
                self.terms
                    .term
                    .session
                    .as_ref()
                    .and_then(TerminalSession::persistent_key)
            })
            .flatten()
            .map(str::to_owned);
        let replace = replaced.is_some();
        let key = replaced.unwrap_or_else(|| {
            if self.holds_key(&base) {
                format!("{base}.{unique}")
            } else {
                base.clone()
            }
        });
        // A session from before keys carried the workspace joins only where it was recorded.
        let legacy = self
            .terms
            .term
            .joining
            .then(|| self.pane_name())
            .filter(|name| {
                let workspace = crate::persist::ws_key(&self.ws.cwd);
                lumen_terminal::terminal_store::restore_all(&self.host.data_dir)
                    .iter()
                    .any(|snapshot| {
                        &snapshot.tab_id == name
                            && crate::persist::ws_key(Path::new(&snapshot.cwd)) == workspace
                    })
            });
        Some(DeferredOpen {
            data_dir: self.host.data_dir.clone(),
            base,
            key,
            unique,
            replace,
            join: self.terms.term.joining,
            legacy,
            held: self.held_keys(),
            run,
            launch: None,
        })
    }

    /// Start the user's shell, in the daemon when it can take it.
    pub(crate) fn spawn_shell_session(
        &self,
        cwd: &Path,
        size: (u16, u16),
        env: &[(&str, &str)],
        config: TerminalConfig,
    ) -> Result<TerminalSession, String> {
        #[cfg(any(unix, windows))]
        if self.daemon_allowed() {
            let choice = lumen_terminal::terminal::shell::default_shell();
            let args: &[&str] = if choice.login { &["-l"] } else { &[] };
            let run = DeferredRun::new(cwd, &choice.program, args, env);
            if let Some(plan) = self.persist_plan(false, Some(run)) {
                return TerminalSession::open_deferred(plan, size, config);
            }
        }
        if env.is_empty() {
            TerminalSession::spawn_shell_with(cwd, size.0, size.1, config)
        } else {
            TerminalSession::spawn_shell_with_env_config(cwd, size.0, size.1, env, config)
        }
    }

    /// Start `run`, in the daemon when it can take it, `replacing` the tab holding its key.
    pub(crate) fn spawn_program_session(
        &self,
        run: &Program<'_>,
        replacing: bool,
        config: TerminalConfig,
    ) -> Result<TerminalSession, String> {
        #[cfg(any(unix, windows))]
        if let Some(plan) = self.persist_plan(
            replacing,
            Some(DeferredRun::new(run.cwd, run.program, run.args, run.env)),
        ) {
            return TerminalSession::open_deferred(plan, (run.rows, run.cols), config);
        }
        #[cfg(not(any(unix, windows)))]
        let _ = replacing;
        TerminalSession::spawn_with_env_config(
            run.cwd,
            run.program,
            run.args,
            run.env,
            run.rows,
            run.cols,
            config,
        )
    }

    #[cfg(any(unix, windows))]
    fn held_keys(&self) -> Vec<String> {
        self.terms
            .term
            .sessions()
            .chain(
                self.terms
                    .term_panes
                    .values()
                    .flat_map(TerminalState::sessions),
            )
            .chain(
                self.terms
                    .parked_terminals
                    .workspaces
                    .values()
                    .flat_map(std::collections::BTreeMap::values)
                    .flat_map(TerminalState::sessions),
            )
            .filter_map(TerminalSession::persistent_key)
            .map(str::to_owned)
            .collect()
    }

    /// The pane's surviving daemon session, else a new shell.
    pub(super) fn open_configured_shell(
        &mut self,
        rows: u16,
        cols: u16,
    ) -> Result<TerminalSession, String> {
        self.terms.term.joining = self.daemon_allowed();
        let session = self.spawn_configured_shell(rows, cols);
        self.terms.term.joining = false;
        if session.is_ok() && self.daemon_allowed() {
            let key = self.terminal_pane_key();
            let cwd = self.ws.cwd.clone();
            self.fleet.agent_status.note_pane_workspace(&key, &cwd);
        }
        session
    }

    /// Join the daemon session `key` of the pane without starting anything.
    fn join_session(&self, key: Option<String>, size: (u16, u16)) -> Option<TerminalSession> {
        #[cfg(any(unix, windows))]
        {
            let mut plan = self.persist_plan(false, None)?;
            plan.join = true;
            if let Some(key) = key {
                plan.base = key;
                plan.legacy = None;
            } else {
                plan.legacy = Some(self.pane_name());
            }
            let config = self.app.settings_ui.prefs().terminal_config();
            TerminalSession::open_deferred(plan, size, config).ok()
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (key, size);
            None
        }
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
        if !ours
            || !self.terminal_tab_open()
            || snapshot.source != "daemon"
            || !self.daemon_allowed()
        {
            return false;
        }
        #[cfg(any(unix, windows))]
        if !lumen_terminal::daemon::socket_path(&self.host.data_dir).exists() {
            return false;
        }
        let (rows, cols) = self.terminal_grid_size();
        let Some(session) = self.join_session(None, (rows, cols)) else {
            return false;
        };
        self.terms.term.session = Some(session);
        self.terms.term.restored = None;
        // The joined tab is identified by its session key, not by the saved screen.
        self.terms.term.remote = None;
        self.terms
            .term
            .store_cache
            .get_or_insert_with(|| lumen_terminal::terminal_store::load(&self.host.data_dir));
        self.terms.term.grid = (rows, cols);
        self.terms.term.dirty = true;
        true
    }

    /// Follow up on sessions that were still reaching the daemon: show the saved screen again
    /// when there was nothing to join, and open tabs for the pane's other detached shells.
    pub(crate) fn settle_deferred_terminals(&mut self) -> bool {
        let mut changed = false;
        if let Some(session) = self.terms.term.session.as_mut() {
            let extra = session.take_siblings();
            if session.failed_to_start() {
                let tab_id = self.pane_session_key();
                if let Some(snapshot) =
                    lumen_terminal::terminal_store::restore_all(&self.host.data_dir)
                        .into_iter()
                        .find(|snapshot| snapshot.tab_id == tab_id)
                {
                    self.terms.term.session = None;
                    self.show_restored(snapshot);
                    changed = true;
                }
            }
            if !extra.is_empty() && self.terms.term.tabs.is_empty() {
                let size = self.terms.term.grid;
                let tabs: Vec<TerminalTabState> = extra
                    .into_iter()
                    .filter_map(|key| self.join_session(Some(key), size))
                    .map(|session| TerminalTabState {
                        session: Some(session),
                        ..TerminalTabState::default()
                    })
                    .collect();
                self.terms.term.tab_index = 0;
                // The strip is the running tab plus these.
                self.terms.term.tabs.extend(tabs);
                changed = true;
            }
        }
        changed
    }
}
