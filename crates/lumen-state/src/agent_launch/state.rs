//! Launching an agent and following the tab it runs in.

use super::*;

impl State {
    pub fn agent_cli(&self, id: &str) -> Option<&AgentCli> {
        let id = lumen_agents::canonical_id(id);
        self.fleet.agent_launch.clis.iter().find(|row| row.id == id)
    }

    /// A CLI detection, session scan or conversation lookup is running, or a prompt waits for
    /// its composer: something only a poll notices finishing.
    pub(crate) fn agent_launch_pending(&self) -> bool {
        self.fleet.agent_launch.detect_job.is_some()
            || self.fleet.agent_launch.sessions_job.is_some()
            || self.fleet.agent_launch.post_start.is_some()
            || self.fleet.agent_launch.hibernate.scan.is_some()
            || self.fleet.agent_launch.maintain.pending()
            || self.agent_registry_loading()
    }

    pub fn agent_failure(&self) -> Option<&AgentFailure> {
        self.fleet.agent_launch.failure.as_ref()
    }

    pub fn dismiss_agent_failure(&mut self) {
        self.fleet.agent_launch.failure = None;
    }

    /// Retry the agent launch that produced the failure card.
    pub fn retry_agent_launch(&mut self) -> bool {
        let Some(request) = self.fleet.agent_launch.last_request.clone() else {
            self.fleet.agent_launch.failure = None;
            return false;
        };
        self.fleet.agent_launch.failure = None;
        self.launch_agent_with(
            &request.agent_id,
            request.model.as_deref(),
            request.permission,
            request.prompt.as_deref(),
        )
    }

    /// Launch an installed CLI agent in the terminal tab with its saved arguments, environment,
    /// model and default prompt.
    pub fn launch_agent_cli(&mut self, id: &str) -> bool {
        self.launch_agent_cli_with(id, None, None)
    }

    /// [`Self::launch_agent_cli`] with a per-launch model and prompt override.
    pub fn launch_agent_cli_with(
        &mut self,
        id: &str,
        model_override: Option<&str>,
        prompt_override: Option<&str>,
    ) -> bool {
        self.launch_agent_with(id, model_override, None, prompt_override)
    }

    /// Start a saved preset: the agent with its instructions, and the model and permission mode
    /// when the preset names them. The administrator policy still limits the mode.
    pub fn launch_agent_preset(
        &mut self,
        id: &str,
        model: &str,
        permission: Option<AgentPermission>,
        instructions: &str,
    ) -> bool {
        self.launch_agent_with(id, Some(model), permission, Some(instructions))
    }

    pub(super) fn launch_agent_with(
        &mut self,
        id: &str,
        model_override: Option<&str>,
        permission_override: Option<AgentPermission>,
        prompt_override: Option<&str>,
    ) -> bool {
        let Some((row, program, env)) = self.launch_target(id) else {
            return false;
        };
        self.pre_trust_for_launch(&row, &env);
        let model = model_override
            .map(str::trim)
            .filter(|model| !model.is_empty())
            .map(str::to_owned)
            .or_else(|| (!row.model.trim().is_empty()).then(|| row.model.trim().to_owned()));
        let prompt = prompt_override
            .map(str::trim)
            .filter(|prompt| !prompt.is_empty())
            .map(str::to_owned)
            .or_else(|| (!row.prompt.trim().is_empty()).then(|| row.prompt.trim().to_owned()));
        let args = split_tokens(&row.args);
        let prefix: Vec<String> = split_tokens(&row.command).into_iter().skip(1).collect();
        let planned = self.plan_agent_launch(
            &row,
            &LaunchChoices {
                program: &program,
                prefix_args: &prefix,
                user_args: &args,
                env: &env,
                model: model.as_deref(),
                prompt: prompt.as_deref(),
                resume: None,
                permission: permission_override,
            },
        );
        self.fleet.agent_launch.last_request = Some(LaunchRequest {
            agent_id: row.id.to_owned(),
            model: model_override.map(str::to_owned),
            prompt: prompt_override.map(str::to_owned),
            permission: permission_override,
        });
        let mut planned = planned;
        add_task_roots(
            row.id,
            &mut planned.args,
            &self.task_extra_roots(&self.ws.cwd),
        );
        let ok = self.spawn_agent_program(&row, planned, row.name, true);
        if ok {
            let permission = permission_of(
                permission_override
                    .unwrap_or_else(|| self.fleet.agent_launch.prefs.permission_for(row.id)),
            );
            self.register_tab_agent(AgentLaunchRecord {
                agent: row.spec.id,
                user_args: args,
                user_env: env,
                model,
                permission,
                session: None,
            });
        }
        ok
    }

    /// Start again the launch that waited for a changed executable to be allowed; false when
    /// it cannot be repeated (a resumed session).
    pub(crate) fn repeat_held_launch(&mut self, agent_id: &str) -> bool {
        let Some(request) = self
            .fleet
            .agent_launch
            .last_request
            .clone()
            .filter(|request| request.agent_id == agent_id)
        else {
            return false;
        };
        self.launch_agent_with(
            &request.agent_id,
            request.model.as_deref(),
            request.permission,
            request.prompt.as_deref(),
        )
    }

    /// The catalog row, its resolved executable and its parsed environment, or a status error
    /// when the agent is unknown, missing, turned off or has a malformed environment.
    pub(crate) fn launch_target(&mut self, id: &str) -> Option<LaunchTarget> {
        let Some(row) = self.agent_cli(id).cloned() else {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.unknown_agent_id",
                &[("id", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&id)))],
            ));
            return None;
        };
        let overridden = split_tokens(&row.command);
        let program = match overridden.split_first() {
            Some((first, _)) => Some(first.clone()),
            None => row.status.path().map(str::to_owned),
        };
        let Some(program) = program else {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.arg0_isn_t_installed_arg1",
                &[
                    (
                        "arg0",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(row.name))),
                    ),
                    (
                        "arg1",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(row.install_hint))),
                    ),
                ],
            ));
            return None;
        };
        if !self.fleet.agent_launch.prefs.agent_enabled(row.id) {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.agent_is_turned_off_in_settings",
                &[("name", lumen_i18n::Arg::Str(row.name))],
            ));
            return None;
        }
        match parse_env(&row.env) {
            Ok(mut env) => {
                // The chosen managed sign-in applies unless the agent's own environment names
                // the same folder variable.
                for (key, value) in self.cli_account_env(row.id) {
                    if !env.iter().any(|(existing, _)| *existing == key) {
                        env.push((key, value));
                    }
                }
                Some((row, program, env))
            }
            Err(err) => {
                self.status = StatusMessage::error(err);
                None
            }
        }
    }

    pub(super) fn spawn_agent_program(
        &mut self,
        row: &AgentCli,
        planned: lumen_agents::launch::LaunchPlan,
        title: &str,
        track_failure: bool,
    ) -> bool {
        if let Some(reason) = &planned.refused {
            self.status = StatusMessage::error(reason.clone());
            return false;
        }
        if self.hold_changed_agent(row.id, row.name, &planned.program) {
            return false;
        }
        let command = format_command(row.program, &planned.args);
        self.fleet.agent_launch.failure = None;
        self.fleet.agent_launch.post_start = None;
        self.begin_agent_run();
        if let Err(err) =
            self.open_terminal_program(&planned.program, &planned.args, &planned.env, title)
        {
            self.fleet.agent_launch.hibernate.pending_run = None;
            if track_failure {
                let observation = lumen_agents::failure::Observation {
                    spawn_error: Some(&err),
                    spawn_not_found: err.contains("No such file") || err.contains("not found"),
                    ..Default::default()
                };
                let classified = lumen_agents::failure::classify(
                    Some(row.spec),
                    lumen_agents::Platform::current(),
                    &observation,
                );
                self.fleet.agent_launch.failure = Some(AgentFailure {
                    agent_id: row.id.to_owned(),
                    name: row.name.to_owned(),
                    summary: lumen_i18n::tr_with("korean.msg.could_not_start_2", &[("err", &err)]),
                    command,
                    output: String::new(),
                    kind: classified.kind,
                    actions: classified.actions,
                    full_output: String::new(),
                });
            }
            return false;
        }
        let background = self.fleet.agent_launch.background;
        if !background {
            self.fleet.agent_launch.running = lumen_agents::spec(row.id).map(|spec| spec.id);
        }
        let process_id = self
            .terms
            .term
            .session
            .as_ref()
            .and_then(|session| session.process_id());
        // The quick-failure watch follows the terminal on screen.
        if track_failure && !background {
            self.fleet.agent_launch.track = Some(LaunchTrack {
                agent_id: row.id.to_owned(),
                name: row.name.to_owned(),
                command,
                started: Instant::now(),
                process_id,
            });
        }
        if let Some(post) = planned.post_start {
            let hidden_run = self
                .fleet
                .agent_launch
                .hibernate
                .spawned_run
                .filter(|_| background);
            self.fleet.agent_launch.post_start =
                Some(PostStartRun::new(post, process_id, hidden_run));
        }
        if !background {
            self.close_agent_catalog();
        }
        true
    }

    /// Start a CLI agent in a terminal tab of `folder` and leave the window as it is: the shown
    /// workspace, tab and focus stay, and another folder's tab waits with its other terminals.
    pub(crate) fn launch_agent_cli_in_background(
        &mut self,
        folder: &Path,
        id: &str,
        prompt: &str,
    ) -> bool {
        self.sync_terminal_pane();
        let elsewhere = folder != self.ws.cwd;
        // Another folder has its own splits; only the primary pane exists in every one.
        let group = if elsewhere {
            lumen_core::dock::PRIMARY_GROUP
        } else {
            self.terms.term.group
        };
        let shown = elsewhere.then(|| {
            let mut pane = self
                .terms
                .parked_terminals
                .workspaces
                .get_mut(&crate::persist::ws_key(folder))
                .and_then(|panes| panes.remove(&group))
                .unwrap_or_default();
            pane.group = group;
            (
                std::mem::replace(&mut self.terms.term, pane),
                std::mem::replace(&mut self.ws.cwd, folder.to_path_buf()),
                self.terms.terminal_error.take(),
            )
        });
        let active = self.terms.term.active_tab_index();
        let tabs = self.terms.term.tab_count();
        let had_session = self.terms.term.session.is_some();
        self.fleet.agent_launch.background = true;
        let started = self.launch_agent_cli_with(id, None, Some(prompt));
        self.fleet.agent_launch.background = false;
        // A new tab was opened beside a live one: the one that was shown stays shown.
        if had_session && self.terms.term.tab_count() > tabs {
            self.terms.term.show_stashed_tab(active);
        }
        if let Some((pane, cwd, error)) = shown {
            let filled = std::mem::replace(&mut self.terms.term, pane);
            self.ws.cwd = cwd;
            self.terms.terminal_error = error;
            if filled.session.is_some() || !filled.tabs.is_empty() {
                self.terms
                    .parked_terminals
                    .workspaces
                    .entry(crate::persist::ws_key(folder))
                    .or_default()
                    .insert(group, filled);
            }
        }
        started
    }

    /// Apply finished detection and session scans, and watch a launched agent for a quick
    /// non-zero exit. Called from `tick`.
    pub(crate) fn poll_agent_launch(&mut self) -> bool {
        let mut changed = self.poll_agent_maintain();
        changed |= self.poll_agent_registry();
        if let Some(job) = self.fleet.agent_launch.detect_job.as_ref() {
            match job.poll() {
                JobPoll::Pending => {}
                JobPoll::Done(statuses) => {
                    self.fleet.agent_launch.detect_job = None;
                    self.fleet.agent_launch.detecting = false;
                    warm_agent_digests(&statuses);
                    for (id, status) in statuses {
                        if let Some(row) = self
                            .fleet
                            .agent_launch
                            .clis
                            .iter_mut()
                            .find(|row| row.id == id)
                        {
                            row.status = status;
                        }
                    }
                    changed = true;
                }
                JobPoll::Lost => {
                    self.fleet.agent_launch.detect_job = None;
                    self.fleet.agent_launch.detecting = false;
                    for row in &mut self.fleet.agent_launch.clis {
                        row.status = AgentCliStatus::Missing;
                    }
                    self.status = StatusMessage::error(lumen_i18n::tr(
                        "state.msg.agent_cli_detection_failed",
                    ));
                    changed = true;
                }
            }
        }
        if let Some(job) = self.fleet.agent_launch.sessions_job.as_ref() {
            match job.poll() {
                JobPoll::Pending => {}
                JobPoll::Done(sessions) => {
                    self.fleet.agent_launch.sessions_job = None;
                    self.fleet.agent_launch.sessions = sessions;
                    self.fleet.agent_launch.sessions_loading = false;
                    changed = true;
                }
                JobPoll::Lost => {
                    self.fleet.agent_launch.sessions_job = None;
                    self.fleet.agent_launch.sessions_loading = false;
                    changed = true;
                }
            }
        }
        let sessions_tab =
            self.layout.inspector_open && self.inspector_tab() == crate::InspectorTab::Agents;
        if (self.fleet.agent_launch.catalog_open || sessions_tab)
            && self.fleet.agent_launch.sessions_job.is_none()
            && self.fleet.agent_launch.sessions_workspace.as_deref() != Some(self.ws.cwd.as_path())
        {
            self.refresh_agent_sessions();
            changed = true;
        }
        if self.poll_agent_track() {
            changed = true;
        }
        if self.poll_post_start() {
            changed = true;
        }
        if self.poll_agent_hibernation() {
            changed = true;
        }
        changed
    }

    pub(super) fn poll_agent_track(&mut self) -> bool {
        let Some(track) = self.fleet.agent_launch.track.clone() else {
            return false;
        };
        if let Some(exit) = self.terminal_exit_info().cloned() {
            self.fleet.agent_launch.track = None;
            let failed = exit.code != 0 || exit.signal.is_some();
            if failed && track.started.elapsed() <= QUICK_FAILURE_WINDOW {
                let output = self.terminal_output_tail();
                let full_output = self.terminal_output_full();
                let summary = exit.describe();
                let observation = lumen_agents::failure::Observation {
                    exit_code: i32::try_from(exit.code).ok(),
                    signal: exit.signal.as_ref().map(|_| 1),
                    output: &full_output,
                    ..Default::default()
                };
                let classified = lumen_agents::failure::classify(
                    lumen_agents::spec(&track.agent_id),
                    lumen_agents::Platform::current(),
                    &observation,
                );
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.arg0_failed_summary",
                    &[
                        (
                            "arg0",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(track.name))),
                        ),
                        (
                            "summary",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&summary)),
                        ),
                    ],
                ));
                self.fleet.agent_launch.failure = Some(AgentFailure {
                    agent_id: track.agent_id,
                    name: track.name,
                    summary,
                    command: track.command,
                    output,
                    kind: classified.kind,
                    actions: classified.actions,
                    full_output,
                });
                return true;
            }
            return false;
        }
        let current_pid = self
            .terms
            .term
            .session
            .as_ref()
            .and_then(|session| session.process_id());
        let missing = self.terms.term.session.is_none();
        let replaced = track.process_id.is_some() && current_pid != track.process_id;
        if missing || replaced {
            self.fleet.agent_launch.track = None;
            return true;
        }
        false
    }

    /// Last non-empty terminal output lines for the failure card.
    pub(super) fn terminal_output_tail(&self) -> String {
        let Some((lines, ..)) = self.terminal_screen() else {
            return String::new();
        };
        let tail: Vec<&str> = lines
            .iter()
            .rev()
            .filter(|line| !line.trim().is_empty())
            .take(FAILURE_TAIL_LINES)
            .map(|line| line.trim_end())
            .collect();
        tail.into_iter().rev().collect::<Vec<_>>().join("\n")
    }

    /// Seed an installed agent for deterministic scenes (no CLI probe).
    pub(crate) fn seed_agent_cli(&mut self, id: &str, version: &str) {
        if let Some(row) = self
            .fleet
            .agent_launch
            .clis
            .iter_mut()
            .find(|row| row.id == id)
        {
            row.status = AgentCliStatus::Installed {
                path: format!("/usr/local/bin/{id}"),
                version: Some(version.to_owned()),
            };
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    /// Replace the detection status of one agent (view/state tests without real CLIs).
    pub fn set_agent_cli_status_for_test(&mut self, id: &str, status: AgentCliStatus) {
        if let Some(row) = self
            .fleet
            .agent_launch
            .clis
            .iter_mut()
            .find(|row| row.id == id)
        {
            row.status = status;
        }
    }

    #[cfg(test)]
    #[cfg(unix)]
    /// Backdate the active launch so a slow-exit failure path can be tested without sleeping.
    pub(crate) fn backdate_agent_launch_for_test(&mut self, age: Duration) {
        if let Some(track) = self.fleet.agent_launch.track.as_mut() {
            track.started = Instant::now() - age;
        }
    }
}
