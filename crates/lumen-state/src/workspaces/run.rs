//! Run and Stop for a worktree: the repository's trusted `runScript` starts in a terminal tab of
//! that worktree, with its port block and project variables, and Stop ends that process.

use std::path::{Path, PathBuf};

use lumen_terminal::terminal::TerminalSession;
use lumen_workspace::repo_config;

use crate::State;
use crate::status::StatusMessage;

/// The shell that runs a script, and its arguments.
fn script_shell(script: &str) -> (String, Vec<String>) {
    if cfg!(windows) {
        ("cmd".to_owned(), vec!["/C".to_owned(), script.to_owned()])
    } else {
        let shell = lumen_terminal::terminal::shell::default_shell().program;
        (shell, vec!["-lc".to_owned(), script.to_owned()])
    }
}

fn is_live(session: Option<&TerminalSession>) -> bool {
    session.is_some_and(|session| !session.exited)
}

impl State {
    /// Give agent processes started in a repository its port block and project variables.
    pub(crate) fn install_worktree_env(&self) {
        let data_dir = self.host.data_dir.clone();
        lumen_common::proc::install_cwd_env(move |cwd| {
            // A child started after the data folder was removed must not make it again.
            if data_dir.is_dir() {
                lumen_workspace::worktree_env::env_for(&data_dir, cwd)
            } else {
                Vec::new()
            }
        });
    }

    /// The first port of the block the worktree at `path` owns.
    #[must_use]
    pub fn worktree_port(&self, path: &str) -> u16 {
        lumen_workspace::worktree_env::port_block(&self.host.data_dir, Path::new(path))
    }

    /// True while the run script of the worktree at `path` is running in some terminal tab.
    #[must_use]
    pub fn worktree_running(&self, path: &str) -> bool {
        let mine = |run_of: Option<&str>| run_of == Some(path);
        std::iter::once(&self.terms.term)
            .chain(self.terms.term_panes.values())
            .chain(
                self.terms
                    .parked_terminals
                    .workspaces
                    .values()
                    .flat_map(std::collections::BTreeMap::values),
            )
            .any(|pane| {
                (mine(pane.run_of.as_deref()) && is_live(pane.session.as_ref()))
                    || pane
                        .tabs
                        .iter()
                        .any(|tab| mine(tab.run_of.as_deref()) && is_live(tab.session.as_ref()))
            })
    }

    /// Run the worktree's script, or stop it while it runs.
    pub fn toggle_worktree_run(&mut self, path: &str) {
        if self.worktree_running(path) {
            self.stop_worktree(path);
        } else {
            self.run_worktree(path);
        }
    }

    /// Switch to the worktree at `path` and start its run script in a terminal tab.
    pub fn run_worktree(&mut self, path: &str) {
        let target = PathBuf::from(path);
        let root = repo_config::main_root(&target);
        let script = repo_config::load_trusted(&self.host.data_dir, &root)
            .map(|settings| settings.run_script)
            .unwrap_or_default();
        if script.is_empty() {
            let key = if repo_config::load(&root).run_script.is_empty() {
                "review_loop.run.no_script"
            } else {
                "review_loop.run.untrusted"
            };
            self.status = StatusMessage::info(lumen_i18n::tr(key));
            self.show_settings_pane(crate::SettingsPane::Repository);
            return;
        }
        let canonical = lumen_common::paths::canonicalize(&target).unwrap_or(target);
        if canonical != self.ws.cwd {
            self.open_workspace_row(path);
            if canonical != self.ws.cwd {
                return;
            }
        }
        let (program, args) = script_shell(&script);
        let title = lumen_i18n::tr("review_loop.run.tab");
        if self
            .open_terminal_program_in(&canonical, &program, &args, &[], &title)
            .is_ok()
        {
            self.terms.term.run_of = Some(path.to_owned());
            let port = self.worktree_port(path);
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "review_loop.run.started",
                &[("port", lumen_i18n::Arg::Usize(usize::from(port)))],
            ));
        }
    }

    /// End the run script of the worktree at `path`; its terminal tab keeps the output.
    pub fn stop_worktree(&mut self, path: &str) {
        let mine = |run_of: Option<&str>| run_of == Some(path);
        let panes = std::iter::once(&mut self.terms.term)
            .chain(self.terms.term_panes.values_mut())
            .chain(
                self.terms
                    .parked_terminals
                    .workspaces
                    .values_mut()
                    .flat_map(std::collections::BTreeMap::values_mut),
            );
        for pane in panes {
            if mine(pane.run_of.as_deref()) {
                if let Some(session) = pane.session.as_mut() {
                    session.kill();
                }
                pane.run_of = None;
                pane.dirty = true;
            }
            for tab in &mut pane.tabs {
                if mine(tab.run_of.as_deref()) {
                    if let Some(session) = tab.session.as_mut() {
                        session.kill();
                    }
                    tab.run_of = None;
                }
            }
        }
        self.status = StatusMessage::info(lumen_i18n::tr("review_loop.run.stopped"));
    }
}
