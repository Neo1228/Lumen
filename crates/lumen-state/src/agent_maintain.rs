//! Installing and updating agent CLIs from inside Lumen.
//!
//! The user asks (Install / Update on an agent row); Lumen shows the exact command in a
//! confirmation; on confirm the command runs in the terminal tab, where its output is visible
//! and Ctrl+C stops it; when the process ends, detection runs again and the agent row shows the
//! new state. A daily check reads each installed agent's newest release from its registry and
//! raises one notification per new version.
//!
//! Nothing runs without the confirmation, and the confirmation shows the same plan that runs:
//! the command is rebuilt from the catalog on confirm, never read back from the dialog.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use lumen_agents::Platform;
use lumen_agents::maintain::{CommandKind, CommandPlan, Installed, Shell};
use lumen_agents::release::{Endpoints, is_newer, latest_version};
use lumen_core::jobs::{Job, JobPoll};
use serde::{Deserialize, Serialize};

use crate::State;
use crate::notify::ToastKind;
use crate::status::StatusMessage;

const STORE_FILE: &str = "agent_updates.json";
/// Seconds between release checks.
const CHECK_EVERY_SECS: u64 = 24 * 60 * 60;

/// What the confirmation shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentCommandPrompt {
    pub agent: &'static str,
    pub name: String,
    pub kind: CommandKind,
    /// The command line, exactly as it runs.
    pub command: String,
    /// The command pipes or chains, so it runs through the login shell.
    pub via_shell: bool,
}

/// What survives a restart.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    /// Unix seconds of the last finished check.
    last_check: u64,
    /// Newest version seen per agent id.
    latest: BTreeMap<String, String>,
    /// Version a notification was shown for, per agent id.
    notified: BTreeMap<String, String>,
}

type Found = Vec<(String, Result<Option<String>, String>)>;

/// A running install or update.
struct CommandRun {
    agent: &'static str,
    kind: CommandKind,
    process: Option<u32>,
    version_before: Option<String>,
    phase: Phase,
}

enum Phase {
    /// The terminal process is running.
    Running,
    /// It ended; detection is running again.
    Detecting { exit: Option<String> },
}

pub(crate) struct MaintainState {
    dir: PathBuf,
    store: Store,
    pub(crate) prompt: Option<AgentCommandPrompt>,
    run: Option<CommandRun>,
    release_job: Option<Job<Found>>,
    endpoints: Endpoints,
    /// The daily check is on for this run (desktop app only).
    armed: bool,
    checking: bool,
    #[cfg(test)]
    shell_override: Option<String>,
    #[cfg(test)]
    plan_override: Option<CommandPlan>,
}

impl MaintainState {
    pub(crate) fn new(data_dir: &Path) -> Self {
        let store = std::fs::read_to_string(data_dir.join(STORE_FILE))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self {
            dir: data_dir.to_path_buf(),
            store,
            prompt: None,
            run: None,
            release_job: None,
            endpoints: Endpoints::default(),
            armed: false,
            checking: false,
            #[cfg(test)]
            shell_override: None,
            #[cfg(test)]
            plan_override: None,
        }
    }

    fn save(&self) {
        if let Ok(text) = serde_json::to_string_pretty(&self.store) {
            let _ = std::fs::create_dir_all(&self.dir);
            let _ = lumen_core::fsutil::write_private(&self.dir.join(STORE_FILE), text);
        }
    }

    pub(crate) fn pending(&self) -> bool {
        self.release_job.is_some() || self.run.is_some()
    }
}

fn now_secs() -> u64 {
    lumen_core::timeutil::now_secs()
}

impl State {
    fn maintain_shell(&self) -> Shell {
        #[cfg(test)]
        if let Some(shell) = self.fleet.agent_launch.maintain.shell_override.as_deref() {
            return Shell::for_platform(Platform::current(), Some(shell));
        }
        Shell::for_platform(
            Platform::current(),
            lumen_common::proc::login_env::var("SHELL").ok().as_deref(),
        )
    }

    /// The plan for `kind` on agent `id`, or `None` when the catalog offers none.
    fn maintain_plan(&self, id: &str, kind: CommandKind) -> Option<CommandPlan> {
        #[cfg(test)]
        if let Some(plan) = self.fleet.agent_launch.maintain.plan_override.clone() {
            return Some(plan);
        }
        let spec = lumen_agents::spec(id)?;
        let shell = self.maintain_shell();
        let platform = Platform::current();
        match kind {
            CommandKind::Install => lumen_agents::maintain::plan_install(spec, platform, &shell),
            CommandKind::Update => {
                let row = self.agent_cli(spec.id)?;
                lumen_agents::maintain::plan_update(
                    spec,
                    platform,
                    Installed {
                        path: row.status.path(),
                        version: row.status.version(),
                    },
                    &shell,
                )
            }
        }
    }

    /// True when Lumen can install `id` itself (the catalog has a command for this platform).
    #[must_use]
    pub fn agent_installable(&self, id: &str) -> bool {
        self.maintain_plan(id, CommandKind::Install).is_some()
    }

    /// True when Lumen can update `id` itself.
    #[must_use]
    pub fn agent_updatable(&self, id: &str) -> bool {
        self.agent_cli(id).is_some_and(|row| row.status.installed())
            && self.maintain_plan(id, CommandKind::Update).is_some()
    }

    /// Ask to install `id`: opens the confirmation with the exact command. False when the
    /// catalog has no command for this platform (the row still offers the install page).
    pub fn request_agent_install(&mut self, id: &str) -> bool {
        self.request_agent_command(id, CommandKind::Install)
    }

    /// Ask to update `id`.
    pub fn request_agent_update(&mut self, id: &str) -> bool {
        self.request_agent_command(id, CommandKind::Update)
    }

    fn request_agent_command(&mut self, id: &str, kind: CommandKind) -> bool {
        if self.fleet.agent_launch.maintain.run.is_some() {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.an_agent_command_is_already_running",
            ));
            return false;
        }
        let Some(spec) = lumen_agents::spec(id) else {
            return false;
        };
        let Some(plan) = self.maintain_plan(spec.id, kind) else {
            return false;
        };
        self.fleet.agent_launch.maintain.prompt = Some(AgentCommandPrompt {
            agent: spec.id,
            name: spec.label.to_owned(),
            kind,
            command: plan.display,
            via_shell: plan.via_shell,
        });
        true
    }

    #[must_use]
    pub fn agent_command_prompt(&self) -> Option<&AgentCommandPrompt> {
        self.fleet.agent_launch.maintain.prompt.as_ref()
    }

    pub fn agent_command_cancel(&mut self) {
        self.fleet.agent_launch.maintain.prompt = None;
    }

    /// Run the confirmed command in the terminal tab.
    pub fn agent_command_confirm(&mut self) {
        let Some(prompt) = self.fleet.agent_launch.maintain.prompt.take() else {
            return;
        };
        let Some(plan) = self.maintain_plan(prompt.agent, prompt.kind) else {
            return;
        };
        // The command that runs is the one the user read.
        if plan.display != prompt.command {
            return;
        }
        // The terminal the command runs in must not sit behind the first-run card.
        self.onboarding_step_aside();
        let title = match prompt.kind {
            CommandKind::Install => crate::i18n::tr_args(
                "state.msg.installing_name",
                &[("name", crate::i18n::Arg::Str(&prompt.name))],
            ),
            CommandKind::Update => crate::i18n::tr_args(
                "state.msg.updating_name",
                &[("name", crate::i18n::Arg::Str(&prompt.name))],
            ),
        };
        let version_before = self
            .agent_cli(prompt.agent)
            .and_then(|row| row.status.version().map(str::to_owned));
        if self
            .open_terminal_program(&plan.program, &plan.args, &[], &title)
            .is_err()
        {
            return;
        }
        let process = self
            .terms
            .term
            .session
            .as_ref()
            .and_then(|session| session.process_id());
        self.fleet.agent_launch.maintain.run = Some(CommandRun {
            agent: prompt.agent,
            kind: prompt.kind,
            process,
            version_before,
            phase: Phase::Running,
        });
    }

    /// The newest version known for `id` when it is newer than the installed one.
    #[must_use]
    pub fn agent_update_available(&self, id: &str) -> Option<&str> {
        let spec = lumen_agents::spec(id)?;
        let installed = self.agent_cli(spec.id)?.status.version()?;
        let latest = self.fleet.agent_launch.maintain.store.latest.get(spec.id)?;
        is_newer(installed, latest).then_some(latest.as_str())
    }

    /// True while a release check runs.
    #[must_use]
    pub fn agent_update_check_running(&self) -> bool {
        self.fleet.agent_launch.maintain.checking
    }

    /// Unix seconds of the last finished release check (0 = never).
    #[must_use]
    pub fn agent_update_last_check(&self) -> u64 {
        self.fleet.agent_launch.maintain.store.last_check
    }

    /// Turn the daily release check on or off.
    pub fn set_check_agent_updates(&mut self, on: bool) {
        self.edit_pane_prefs(|p| p.check_agent_updates = on);
    }

    /// Start the daily check for the desktop app: one pass at once when it is due.
    pub fn agent_updates_arm(&mut self) {
        self.fleet.agent_launch.maintain.armed = true;
    }

    /// Check the registries now, whether or not it is due.
    pub fn check_agent_updates_now(&mut self) {
        if self.fleet.agent_launch.maintain.release_job.is_some() {
            return;
        }
        let targets: Vec<(String, lumen_agents::ReleaseSource)> = self
            .agent_clis()
            .iter()
            .filter(|row| row.status.installed())
            .filter(|row| self.fleet.agent_launch.prefs.agent_enabled(row.id))
            .filter_map(|row| {
                let spec = lumen_agents::spec(row.id)?;
                (spec.update.source != lumen_agents::ReleaseSource::None)
                    .then(|| (spec.id.to_owned(), spec.update.source))
            })
            .collect();
        let endpoints = self.fleet.agent_launch.maintain.endpoints.clone();
        self.fleet.agent_launch.maintain.checking = true;
        self.fleet.agent_launch.maintain.release_job = Some(Job::spawn(move || {
            targets
                .into_iter()
                .map(|(id, source)| (id, latest_version(source, &endpoints)))
                .collect()
        }));
    }

    /// Advance the daily schedule, a finished release check and a running command. From `tick`.
    pub(crate) fn poll_agent_maintain(&mut self) -> bool {
        let mut changed = self.poll_release_job();
        changed |= self.poll_command_run();
        let maintain = &self.fleet.agent_launch.maintain;
        if maintain.armed
            && self.fleet.agent_launch.prefs.check_agent_updates
            && maintain.release_job.is_none()
            && !self.fleet.agent_launch.detecting
            && self.agent_clis().iter().any(|row| row.status.installed())
            && now_secs().saturating_sub(maintain.store.last_check) >= CHECK_EVERY_SECS
        {
            self.check_agent_updates_now();
        }
        changed
    }

    fn poll_release_job(&mut self) -> bool {
        let Some(job) = self.fleet.agent_launch.maintain.release_job.as_ref() else {
            return false;
        };
        let found = match job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(found) => found,
            JobPoll::Lost => Vec::new(),
        };
        self.fleet.agent_launch.maintain.release_job = None;
        self.fleet.agent_launch.maintain.checking = false;
        let mut notices: Vec<(String, String, String)> = Vec::new();
        for (id, result) in found {
            let Ok(Some(latest)) = result else {
                continue;
            };
            let installed = self
                .agent_cli(&id)
                .and_then(|row| row.status.version().map(str::to_owned));
            let store = &mut self.fleet.agent_launch.maintain.store;
            store.latest.insert(id.clone(), latest.clone());
            let announced = store.notified.get(&id).is_some_and(|seen| *seen == latest);
            if !announced
                && installed
                    .as_deref()
                    .is_some_and(|installed| is_newer(installed, &latest))
            {
                store.notified.insert(id.clone(), latest.clone());
                let name =
                    lumen_agents::spec(&id).map_or_else(|| id.clone(), |s| s.label.to_owned());
                notices.push((id, name, latest));
            }
        }
        // A failed check counts too: the next try is tomorrow, not every tick.
        self.fleet.agent_launch.maintain.store.last_check = now_secs();
        self.fleet.agent_launch.maintain.save();
        for (_, name, latest) in notices {
            let title = crate::i18n::tr_args(
                "state.msg.name_update_available",
                &[("name", crate::i18n::Arg::Str(&name))],
            );
            let body = crate::i18n::tr_args(
                "state.msg.name_version_is_out_update_from_settings",
                &[
                    ("name", crate::i18n::Arg::Str(&name)),
                    ("version", crate::i18n::Arg::Str(&latest)),
                ],
            );
            self.push_toast(ToastKind::Job, &title, &body, "", None);
        }
        true
    }

    fn poll_command_run(&mut self) -> bool {
        let Some(run) = self.fleet.agent_launch.maintain.run.as_ref() else {
            return false;
        };
        match &run.phase {
            Phase::Running => {
                let process = run.process;
                // An exited process may no longer report its id; the same session is still it.
                let ours = |session: &lumen_terminal::terminal::TerminalSession| {
                    session.process_id() == process || session.process_id().is_none()
                };
                let alive = self
                    .terms
                    .term
                    .session
                    .as_ref()
                    .is_some_and(|session| session.exit_info().is_none() && ours(session));
                if alive {
                    return false;
                }
                let exit = self
                    .terms
                    .term
                    .session
                    .as_ref()
                    .filter(|session| ours(session))
                    .and_then(|session| session.exit_info())
                    .map(lumen_terminal::terminal::ExitInfo::describe);
                self.refresh_agent_clis();
                if let Some(run) = self.fleet.agent_launch.maintain.run.as_mut() {
                    run.phase = Phase::Detecting { exit };
                }
                true
            }
            Phase::Detecting { .. } => {
                if self.fleet.agent_launch.detecting {
                    return false;
                }
                let Some(run) = self.fleet.agent_launch.maintain.run.take() else {
                    return false;
                };
                let Phase::Detecting { exit } = run.phase else {
                    return false;
                };
                self.finish_command_run(run.agent, run.kind, run.version_before.as_deref(), exit);
                true
            }
        }
    }

    fn finish_command_run(
        &mut self,
        agent: &'static str,
        kind: CommandKind,
        before: Option<&str>,
        exit: Option<String>,
    ) {
        let name = lumen_agents::spec(agent).map_or(agent, |spec| spec.label);
        if kind == CommandKind::Install {
            // The provider rows must offer the next step, not Install again.
            self.connections_check_again();
        }
        let now = self.agent_cli(agent).map(|row| {
            (
                row.status.installed(),
                row.status.version().map(str::to_owned),
            )
        });
        let (installed, version) = now.unwrap_or((false, None));
        let name_arg = crate::i18n::Arg::Str(name);
        let message = match (kind, installed) {
            (CommandKind::Install, true) => StatusMessage::success(crate::i18n::tr_args(
                "state.msg.name_is_installed",
                &[("name", name_arg)],
            )),
            (CommandKind::Update, true) => {
                let version = version.as_deref().unwrap_or("?");
                if version == before.unwrap_or("")
                    && exit.is_some()
                    && !exit_is_clean(exit.as_deref())
                {
                    StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.name_update_did_not_finish_exit",
                        &[
                            ("name", name_arg),
                            ("exit", crate::i18n::Arg::Str(exit.as_deref().unwrap_or(""))),
                        ],
                    ))
                } else {
                    StatusMessage::success(crate::i18n::tr_args(
                        "state.msg.name_is_now_at_version",
                        &[
                            ("name", name_arg),
                            ("version", crate::i18n::Arg::Str(version)),
                        ],
                    ))
                }
            }
            (_, false) => StatusMessage::error(crate::i18n::tr_args(
                "state.msg.name_install_did_not_finish_exit",
                &[
                    ("name", name_arg),
                    (
                        "exit",
                        crate::i18n::Arg::Str(exit.as_deref().unwrap_or("closed")),
                    ),
                ],
            )),
        };
        self.status = message;
    }

    #[cfg(all(test, unix))]
    pub(crate) fn set_maintain_plan_for_test(&mut self, plan: CommandPlan) {
        self.fleet.agent_launch.maintain.plan_override = Some(plan);
    }

    #[cfg(test)]
    pub(crate) fn set_maintain_endpoints_for_test(&mut self, endpoints: Endpoints) {
        self.fleet.agent_launch.maintain.endpoints = endpoints;
    }

    #[cfg(all(test, unix))]
    pub(crate) fn set_detect_path_for_test(&mut self, path: &str) {
        self.fleet.agent_launch.detect_path_override = Some(path.to_owned());
    }
}

fn exit_is_clean(exit: Option<&str>) -> bool {
    exit.is_none_or(|text| text == "exited with code 0" || text == "exited")
}
