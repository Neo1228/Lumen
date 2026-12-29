//! External-agent status tracking in native Rust.
//!
//! Three channels feed one four-state store (`working | blocked | waiting | done`):
//! 1. **Managed hooks** — a loopback HTTP server with a per-launch token, an endpoint file and a
//!    hook script written into the data dir, referenced by each CLI's own hook config through an
//!    opt-in installer.
//! 2. **OSC 7501** — the program's own state from the terminal stream, parsed in
//!    `lumen-terminal`, with the probe answered by the terminal.
//! 3. **Title glyph and foreground process** — legacy fallback where neither channel speaks.
//!
//! Precedence is strict: hooks win; OSC 7501 fills in where hooks are absent or silent for two
//! minutes on a state the program has left; titles and process presence cover the rest. The
//! store feeds workspace card dots, notifications, the status-bar attention pill and the
//! dashboard through their existing state.

mod hook_server;
mod install;
mod model;
mod normalize;
mod presence;
mod scripts;
mod store;
#[cfg(test)]
mod tests;
mod title;

use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use lumen_core::jobs::{Job, JobPoll};

use crate::State;
use crate::notify::ToastKind;

pub use self::hook_server::{
    HookEndpoint, HookServer, MAX_HOOK_BODY_BYTES, MAX_HOOK_HEAD_BYTES, tokens_match,
};
pub use self::install::{
    ConfigStyle, GATED_AGENTS, InstallState, InstallStatus, InstallerSpec, MANAGED_AGENTS, install,
    install_all, installer_spec, remove, remove_all, status, status_all, user_home,
};
pub use self::model::{
    AGENT_AUTH_BLOCK_QUIET_MS, AGENT_DONE_QUIET_MS, AgentOutcome, AgentStatusState, DotState,
    HOOK_SILENCE_BEFORE_PROGRAM_STATUS_FALLBACK_MS, HookUpdate, ProgramStatusFacet,
    STATUS_HOOK_PROTOCOL_VERSION, StatusNotice, StatusOrigin, StatusPayload, StatusTransition,
    SubagentRow,
};
pub use self::normalize::normalize_hook;
pub use self::presence::{ForegroundProcess, agent_from_argv, foreground_process};
pub use self::scripts::{
    AGENT_HOOKS_DIR, ENDPOINT_FILE, GATE_EVERYWHERE, HookIngress, SCRIPTS_DIR, SPOOL_DIR,
    agent_hooks_dir, endpoint_path, hook_command, posix_script, script_path, spool_dir,
    windows_script, write_endpoint_file, write_hook_script,
};
pub use self::store::{AgentPhase, AgentStatusRow, AgentStatusStore, app_agent_type};
pub use self::title::{TitleStatus, classify_title};

pub(crate) fn real_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// Status state owned by [`State`].
pub struct AgentStatusTracker {
    pub store: AgentStatusStore,
    pub server: Option<HookServer>,
    pub install_statuses: Vec<InstallStatus>,
    /// Title last seen per pane, so unchanged titles do not re-classify.
    pane_titles: HashMap<String, String>,
    /// Workspace directory a pane was launched in.
    pane_workspaces: HashMap<String, String>,
    last_presence: Option<std::time::Instant>,
    /// The `ps` lookup of a terminal's foreground process, running off the UI thread.
    presence_job: Option<(String, Job<Option<ForegroundProcess>>)>,
    last_persist_ms: u64,
    /// The user asked to turn hooks on; the consent dialog must confirm before any config write.
    pub consent_pending: bool,
}

impl std::fmt::Debug for AgentStatusTracker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentStatusTracker")
            .field("rows", &self.store.rows().count())
            .field("server", &self.server.as_ref().map(HookServer::port))
            .field("install_statuses", &self.install_statuses.len())
            .field("consent_pending", &self.consent_pending)
            .finish()
    }
}

impl AgentStatusTracker {
    pub fn new(data_dir: &Path) -> Self {
        let mut store = AgentStatusStore::new();
        let last = agent_hooks_dir(data_dir).join("last-status.json");
        for row in AgentStatusStore::load_from(&last) {
            store.upsert_restored(row);
        }
        Self {
            store,
            server: None,
            install_statuses: Vec::new(),
            pane_titles: HashMap::new(),
            pane_workspaces: HashMap::new(),
            last_presence: None,
            presence_job: None,
            last_persist_ms: 0,
            consent_pending: false,
        }
    }

    /// Environment variables for a terminal pane, empty while hooks are off.
    pub fn hook_env(&self, pane_key: &str) -> Vec<(String, String)> {
        self.server
            .as_ref()
            .map(|server| server.pty_env(pane_key))
            .unwrap_or_default()
    }

    pub fn port(&self) -> Option<u16> {
        self.server.as_ref().map(HookServer::port)
    }

    /// Remember the directory a terminal pane lives in.
    pub fn note_pane_workspace(&mut self, pane_key: &str, workspace: &Path) {
        self.pane_workspaces.insert(
            pane_key.to_owned(),
            workspace.to_string_lossy().into_owned(),
        );
    }

    pub fn pane_workspace(&self, pane_key: &str) -> Option<&str> {
        self.pane_workspaces.get(pane_key).map(String::as_str)
    }
}

impl State {
    /// Stable key for the currently shown terminal pane, used in env, hooks and status rows.
    pub fn terminal_pane_key(&self) -> String {
        match self.terms.term.agent.as_ref() {
            Some(agent) => agent.pane_key.clone(),
            None => format!("pane:{}", self.terms.term.group),
        }
    }

    /// Start the loopback hook server if it is not running yet.
    pub fn agent_status_start_server(&mut self) -> Result<(), String> {
        if self.fleet.agent_status.server.is_some() {
            return Ok(());
        }
        let endpoint = endpoint_path(&self.host.data_dir);
        let preferred = std::fs::read_to_string(endpoint).ok().and_then(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix("LUMEN_AGENT_HOOK_PORT="))
                .and_then(|port| port.trim().parse::<u16>().ok())
        });
        let env_label = if cfg!(debug_assertions) {
            "dev"
        } else {
            "prod"
        };
        let server = HookServer::start(&self.host.data_dir, env_label, preferred)?;
        self.fleet.agent_status.server = Some(server);
        Ok(())
    }

    /// True when managed hooks are enabled in preferences.
    pub fn agent_status_hooks_enabled(&self) -> bool {
        self.app.settings_ui.prefs.agent_status_hooks
    }

    pub fn agent_status_hooks_consented(&self) -> bool {
        self.app.settings_ui.prefs.agent_status_hooks_consented
    }

    /// True while the explicit consent dialog waits for the user.
    pub fn agent_status_consent_pending(&self) -> bool {
        self.fleet.agent_status.consent_pending
    }

    /// Close the consent dialog without writing any third-party config.
    pub fn agent_status_cancel_consent(&mut self) {
        self.fleet.agent_status.consent_pending = false;
    }

    /// Confirm the consent dialog: install hooks, enable the pref, start the server.
    pub fn agent_status_confirm_hooks(&mut self) {
        self.fleet.agent_status.consent_pending = false;
        match self.agent_status_enable_hooks(None) {
            Ok(_) => {
                self.status = crate::StatusMessage::info(crate::i18n::tr(
                    "state.msg.agent_status_hooks_enabled",
                ));
            }
            Err(err) => {
                self.status = crate::StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.agent_status_hooks_failed",
                    &[("err", crate::i18n::Arg::Str(&err))],
                ));
            }
        }
    }

    /// Settings switch: on asks for consent first (or installs when already consented); off
    /// removes the managed entries.
    pub fn agent_status_toggle_hooks(&mut self, on: bool) {
        if on {
            if self.agent_status_hooks_consented() {
                match self.agent_status_enable_hooks(None) {
                    Ok(_) => {
                        self.status = crate::StatusMessage::info(crate::i18n::tr(
                            "state.msg.agent_status_hooks_enabled",
                        ));
                    }
                    Err(err) => {
                        self.status = crate::StatusMessage::error(crate::i18n::tr_args(
                            "state.msg.agent_status_hooks_failed",
                            &[("err", crate::i18n::Arg::Str(&err))],
                        ));
                    }
                }
            } else {
                self.fleet.agent_status.consent_pending = true;
            }
        } else {
            self.agent_status_disable_hooks(None);
            self.status = crate::StatusMessage::info(crate::i18n::tr(
                "state.msg.agent_status_hooks_disabled",
            ));
        }
    }

    /// Confirm the consent dialog: install hooks for every managed agent, enable the pref and
    /// start the loopback server. `home` overrides the user's home for tests.
    pub fn agent_status_enable_hooks(
        &mut self,
        home: Option<&Path>,
    ) -> Result<Vec<InstallStatus>, String> {
        let home = home
            .map(Path::to_path_buf)
            .or_else(user_home)
            .ok_or_else(|| crate::i18n::tr("korean.msg.home_directory_not_found"))?;
        let statuses = install_all(&home, &self.host.data_dir);
        self.fleet.agent_status.install_statuses = statuses.clone();
        self.app.settings_ui.prefs.agent_status_hooks = true;
        self.app.settings_ui.prefs.agent_status_hooks_consented = true;
        self.fleet.agent_status.consent_pending = false;
        self.save_prefs();
        self.agent_status_start_server()?;
        Ok(statuses)
    }

    /// Turn hooks off: remove the managed entries, stop the server and save the pref.
    /// `home` overrides the user's home for tests.
    pub fn agent_status_disable_hooks(&mut self, home: Option<&Path>) -> Vec<InstallStatus> {
        let statuses = home
            .map(Path::to_path_buf)
            .or_else(user_home)
            .map(|home| remove_all(&home, &self.host.data_dir))
            .unwrap_or_default();
        self.fleet.agent_status.install_statuses = statuses.clone();
        self.app.settings_ui.prefs.agent_status_hooks = false;
        self.fleet.agent_status.consent_pending = false;
        self.save_prefs();
        if let Some(mut server) = self.fleet.agent_status.server.take() {
            server.stop();
        }
        statuses
    }

    /// Restore persisted status rows and start the server when hooks are enabled.
    pub fn agent_status_startup(&mut self) {
        if self.host.headless {
            self.fleet.agent_status.install_statuses.clear();
            return;
        }
        if self.app.settings_ui.prefs.agent_status_hooks {
            let _ = self.agent_status_start_server();
        }
        if let Some(home) = user_home() {
            if self.app.settings_ui.prefs.agent_status_hooks {
                install::refresh_gates(&home, &self.host.data_dir);
            }
            self.fleet.agent_status.install_statuses = status_all(&home, &self.host.data_dir);
        }
    }

    /// Apply one received hook request (normalised and stored). Returns true when a row changed.
    pub fn agent_status_apply_ingress(&mut self, ingress: HookIngress, now_ms: u64) -> bool {
        self.authorship_record_hook(&ingress.body);
        let Some(update) =
            normalize_hook(&ingress.source, &ingress.body, &ingress.pane_key, now_ms)
        else {
            return false;
        };
        let workspace = update.payload.workspace.clone().or_else(|| {
            self.fleet
                .agent_status
                .pane_workspace(&ingress.pane_key)
                .map(str::to_owned)
        });
        let changed = self
            .fleet
            .agent_status
            .store
            .apply_hook(update, now_ms)
            .is_some();
        if let Some(workspace) = workspace {
            self.fleet
                .agent_status
                .store
                .set_pane_workspace(&ingress.pane_key, &workspace);
        }
        changed
    }

    /// Drain channel events, advance quiet gates and update notifications. Returns true when a
    /// status row or a notification changed state.
    pub fn agent_status_tick(&mut self) -> bool {
        self.agent_status_tick_at(real_now_ms())
    }

    /// [`Self::agent_status_tick`] with an explicit clock (milliseconds) for deterministic tests.
    pub fn agent_status_tick_at(&mut self, now: u64) -> bool {
        let mut changed = false;
        if let Some(server) = self.fleet.agent_status.server.as_ref() {
            for ingress in server.drain() {
                changed |= self.agent_status_apply_ingress(ingress, now);
            }
        }
        changed |= self.agent_status_poll_terminal(now);
        let before = self.fleet.agent_status.store.rows().count();
        self.fleet.agent_status.store.tick(now);
        if self.fleet.agent_status.store.rows().count() != before {
            changed = true;
        }
        changed |= self.agent_status_emit_notices(now);
        if changed && now.saturating_sub(self.fleet.agent_status.last_persist_ms) >= 2_000 {
            self.fleet.agent_status.last_persist_ms = now;
            let path = agent_hooks_dir(&self.host.data_dir).join("last-status.json");
            let _ = self.fleet.agent_status.store.save_to(&path);
        }
        changed
    }

    fn agent_status_poll_terminal(&mut self, now: u64) -> bool {
        let pane_key = self.terminal_pane_key();
        let workspace = if let Some(cwd) = self.terminal_cwd() {
            cwd.to_string_lossy().into_owned()
        } else {
            self.ws.cwd.to_string_lossy().into_owned()
        };
        self.fleet
            .agent_status
            .note_pane_workspace(&pane_key, Path::new(&workspace));
        let Some(session) = self.terms.term.session.as_mut() else {
            return false;
        };
        let events = session.take_program_status();
        let title = session.title().filter(|_| !self.host.scene_fixed);
        let pid = session.process_id();
        let exited = session.exited;
        let mut changed = false;
        for event in events {
            self.fleet
                .agent_status
                .store
                .apply_program_status(&pane_key, event, now);
            changed = true;
        }
        if self
            .fleet
            .agent_status
            .store
            .set_pane_workspace(&pane_key, &workspace)
        {
            changed = true;
        }
        if let Some(title) = title {
            let unchanged = self
                .fleet
                .agent_status
                .pane_titles
                .get(&pane_key)
                .is_some_and(|seen| *seen == title);
            if !unchanged {
                self.fleet
                    .agent_status
                    .pane_titles
                    .insert(pane_key.clone(), title.clone());
                if self.fleet.agent_status.store.apply_title(
                    &pane_key,
                    &title,
                    Some(&workspace),
                    now,
                ) {
                    changed = true;
                }
            }
        }
        // Only a focused window looks: the lookup spawns `ps` twice and the answer is for a
        // person watching the terminal.
        if !self.host.headless
            && !self.host.scene_fixed
            && self.terminal_visible_live()
            && self.window_focused()
        {
            if let Some((key, job)) = self.fleet.agent_status.presence_job.take() {
                match job.poll() {
                    JobPoll::Pending => self.fleet.agent_status.presence_job = Some((key, job)),
                    JobPoll::Done(Some(process)) if key == pane_key => {
                        let agent = agent_from_argv(&process.argv);
                        let found = agent.map(|id| (id, process.pid));
                        changed |= self.fleet.agent_status.store.apply_process(
                            &pane_key,
                            found,
                            Some(&workspace),
                            now,
                        );
                    }
                    JobPoll::Done(_) | JobPoll::Lost => {}
                }
            }
            let due = self.fleet.agent_status.presence_job.is_none()
                && self
                    .fleet
                    .agent_status
                    .last_presence
                    .is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(5));
            if due {
                self.fleet.agent_status.last_presence = Some(std::time::Instant::now());
                if exited {
                    changed |= self
                        .fleet
                        .agent_status
                        .store
                        .apply_process(&pane_key, None, None, now);
                } else if let Some(pid) = pid {
                    self.fleet.agent_status.presence_job = Some((
                        pane_key.clone(),
                        Job::spawn(move || foreground_process(pid)),
                    ));
                }
            }
        }
        changed
    }

    fn agent_status_emit_notices(&mut self, _now: u64) -> bool {
        let notices = self.fleet.agent_status.store.drain_notices();
        let mut changed = false;
        for notice in notices {
            changed = true;
            let workspace = self
                .fleet
                .agent_status
                .store
                .row(&notice.pane_key)
                .and_then(|row| row.workspace.clone())
                .or_else(|| {
                    self.fleet
                        .agent_status
                        .pane_workspace(&notice.pane_key)
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| self.ws.cwd.to_string_lossy().into_owned());
            let agent = notice.agent_type.clone();
            let detail = notice.detail.clone().unwrap_or_default();
            let target = crate::dashboard::agent_rows::pane_target(&workspace, &notice.pane_key);
            match notice.transition {
                StatusTransition::NeedsInput => {
                    let title = crate::i18n::tr_with("korean.msg.needs_you", &[("agent", &agent)]);
                    let body = if detail.is_empty() {
                        crate::i18n::tr("korean.msg.waiting_for_input")
                    } else {
                        detail
                    };
                    self.push_inbox(&title, &body, "approval", &target);
                    self.push_toast(ToastKind::Approval, &title, &body, &target, None);
                    let workspace = Path::new(&workspace);
                    let _ = self.dispatch_scoped(
                        "approval",
                        workspace,
                        &title,
                        &crate::attention::folder_name(workspace),
                        false,
                        &target,
                    );
                }
                StatusTransition::TurnFinished | StatusTransition::Errored => {
                    let finished = notice.transition == StatusTransition::TurnFinished;
                    let title = crate::i18n::tr_with(
                        if finished {
                            "settings_a.inbox.agent_finished"
                        } else {
                            "settings_a.inbox.agent_failed"
                        },
                        &[("agent", &agent)],
                    );
                    let body = if detail.is_empty() {
                        crate::i18n::tr_with(
                            "korean.msg.stopped_in_the_terminal",
                            &[("agent", &agent)],
                        )
                    } else {
                        detail
                    };
                    let kind = if finished { "agent" } else { "error" };
                    let toast = if finished {
                        ToastKind::Agent
                    } else {
                        ToastKind::Error
                    };
                    self.push_inbox(&title, &body, kind, &target);
                    self.push_toast(toast, &title, &body, &target, None);
                    let _ = self.dispatch_desktop(
                        if finished { "agent" } else { "error" },
                        Path::new(&workspace),
                        &title,
                        &body,
                        false,
                    );
                    self.mark_workspace_unread(Path::new(&workspace), &agent);
                }
                StatusTransition::PromptSubmitted => {}
            }
        }
        changed
    }

    /// Rolled-up external-agent dot for a workspace path.
    pub fn agent_status_workspace_dot(&self, workspace: &str) -> Option<DotState> {
        let mut best: Option<(u8, DotState)> = None;
        let workspace_path = Path::new(workspace);
        for row in self.fleet.agent_status.store.rows() {
            let Some(row_workspace) = row.workspace.as_deref() else {
                continue;
            };
            let belongs = row_workspace == workspace
                || Path::new(row_workspace).starts_with(workspace_path)
                || {
                    let canonical_row = lumen_common::paths::canonicalize(row_workspace).ok();
                    let canonical_ws = lumen_common::paths::canonicalize(workspace_path).ok();
                    matches!((canonical_row, canonical_ws), (Some(a), Some(b)) if a.starts_with(&b))
                };
            if !belongs {
                continue;
            }
            let Some(dot) = row.dot_state() else {
                continue;
            };
            let rank = match dot {
                DotState::NeedsYou => 0,
                DotState::Working => 1,
                DotState::Failed => 2,
                DotState::Done => 3,
            };
            if best.is_none_or(|(best_rank, _)| rank < best_rank) {
                best = Some((rank, dot));
            }
        }
        best.map(|(_, dot)| dot)
    }

    /// External-agent rows in a workspace, for the sidebar card and tests.
    pub fn agent_status_rows_for_workspace(&self, workspace: &str) -> Vec<&AgentStatusRow> {
        let workspace_path = Path::new(workspace);
        self.fleet
            .agent_status
            .store
            .rows()
            .filter(|row| {
                row.workspace.as_deref().is_some_and(|row_workspace| {
                    row_workspace == workspace
                        || Path::new(row_workspace).starts_with(workspace_path)
                })
            })
            .collect()
    }
}
