//! Automations: scheduling, running and the /automations command.

use std::path::PathBuf;

use lumen_core::jobs::{Job, JobPoll};
use lumen_core::timeutil::now_secs;
use lumen_workspace::automations::RunStatus;

use crate::State;
use crate::status::StatusMessage;
use crate::util::{shorten, split_tokens};
use crate::workspaces::AgentMarkState;

/// How long a launched run that never showed activity stays watched.
const INFLIGHT_IDLE_GIVE_UP_SECS: u64 = 600;
/// How long any launched run stays watched.
const INFLIGHT_MAX_SECS: u64 = 24 * 3600;

/// A launched automation run the state watches until its agent finishes.
#[derive(Clone, Debug)]
pub(crate) struct InflightRun {
    automation_id: String,
    started_unix: u64,
    detail: String,
    workspace: String,
    /// The agent was seen working (or waiting), so a later quiet means it finished.
    saw_activity: bool,
}

impl State {
    pub fn toggle_automation_enabled(&mut self, id: &str) {
        let Some(item) = self
            .automation
            .automations
            .items
            .iter()
            .find(|item| item.id == id)
        else {
            return;
        };
        let next = !item.enabled;
        match lumen_workspace::automations::set_enabled(&mut self.automation.automations, id, next)
            .and_then(|()| lumen_workspace::automations::save(&self.automation.automations))
        {
            Ok(()) => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.automation_id_arg0",
                    &[
                        ("id", crate::i18n::Arg::Str(&crate::i18n::display_arg(&id))),
                        (
                            "arg0",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(
                                &(if next {
                                    crate::i18n::tr("settings.enabled")
                                } else {
                                    crate::i18n::tr("skills.disabled")
                                }),
                            )),
                        ),
                    ],
                ));
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.automation_error_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ))
            }
        }
    }

    pub fn run_automation_now(&mut self, id: &str) {
        match self.run_automation(id) {
            Ok(message) => self.status = StatusMessage::from(message),
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.automation_error_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ))
            }
        }
    }

    pub fn remove_automation(&mut self, id: &str) {
        match lumen_workspace::automations::remove(&mut self.automation.automations, id)
            .and_then(|()| lumen_workspace::automations::save(&self.automation.automations))
        {
            Ok(()) => {
                self.status = StatusMessage::success(crate::i18n::tr_args(
                    "state.msg.removed_automation_id",
                    &[("id", crate::i18n::Arg::Str(&crate::i18n::display_arg(&id)))],
                ))
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.automation_error_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ))
            }
        }
    }

    /// Start an automation run. A non-empty precheck runs on a worker thread and finishes in
    /// `poll_automation_job`, so the UI never blocks on it; an empty precheck finishes at once.
    pub(super) fn run_automation(&mut self, selector: &str) -> Result<String, String> {
        if self.automation.automation_job.is_some() {
            return Err(crate::i18n::tr(
                "state.msg.another_automation_is_still_running_its_precheck",
            ));
        }
        let automation =
            lumen_workspace::automations::begin_run(&self.automation.automations, selector)?;
        if let Some(kind) = crate::workspaces::hidden_kind_for(
            &self.host.data_dir,
            std::path::Path::new(&automation.workspace),
        ) {
            let (status, detail) = match kind {
                crate::workspaces::HiddenKind::Sleeping => (
                    RunStatus::SkippedSleeping,
                    crate::i18n::tr_args(
                        "state.msg.workspace_workspace_is_sleeping_wake_it_to_run_this_automation",
                        &[(
                            "workspace",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(
                                &(automation.workspace),
                            )),
                        )],
                    ),
                ),
                crate::workspaces::HiddenKind::Archived => (
                    RunStatus::SkippedArchived,
                    crate::i18n::tr_args(
                        "state.msg.workspace_workspace_is_archived_restore_it_to_run_this_a_6cf8b63",
                        &[(
                            "workspace",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(
                                &(automation.workspace),
                            )),
                        )],
                    ),
                ),
            };
            let run = lumen_workspace::automations::finish_run_skipped(
                &mut self.automation.automations,
                &automation,
                status,
                &detail,
                &self.host.data_dir,
                now_secs(),
            )?;
            return Ok(crate::i18n::tr_args(
                "state.msg.automation_id_status_workspace_workspace",
                &[
                    (
                        "id",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(run.automation_id))),
                    ),
                    (
                        "status",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(run.status))),
                    ),
                    (
                        "workspace",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(kind.label()))),
                    ),
                ],
            ));
        }
        if automation.precheck.trim().is_empty() {
            let outcome = lumen_workspace::automations::run_precheck(&automation);
            return self.finish_automation(&automation, outcome);
        }
        let id = automation.id.clone();
        let worker = automation.clone();
        self.automation.automation_job = Some((
            Job::spawn(move || lumen_workspace::automations::run_precheck(&worker)),
            automation,
        ));
        Ok(crate::i18n::tr_args(
            "state.msg.automation_id_checking",
            &[("id", crate::i18n::Arg::Str(&crate::i18n::display_arg(&id)))],
        ))
    }

    fn finish_automation(
        &mut self,
        automation: &lumen_workspace::automations::Automation,
        outcome: Result<(), String>,
    ) -> Result<String, String> {
        let now = now_secs();
        let run = lumen_workspace::automations::finish_run(
            &mut self.automation.automations,
            automation,
            outcome,
            &self.host.data_dir,
            now,
        )?;
        let mut run = run;
        if run.status == RunStatus::Dispatching {
            let (status, detail) = match self.dispatch_automation_run(automation, &run) {
                Ok(()) => (RunStatus::Dispatched, run.detail.clone()),
                Err(reason) => (RunStatus::DispatchFailed, reason),
            };
            run = lumen_workspace::automations::record_outcome(
                &self.host.data_dir,
                &run.automation_id,
                run.started_unix,
                status,
                &detail,
            )?;
            if run.status == RunStatus::DispatchFailed {
                return Err(run.detail);
            }
            let workspace = PathBuf::from(lumen_workspace::automations::workspace_for_run(
                automation,
                &run.detail,
            ));
            self.automation.automation_inflight.push(InflightRun {
                automation_id: run.automation_id.clone(),
                started_unix: run.started_unix,
                detail: run.detail.clone(),
                workspace: lumen_common::paths::canonicalize(&workspace)
                    .unwrap_or(workspace)
                    .to_string_lossy()
                    .into_owned(),
                saw_activity: false,
            });
        }
        Ok(crate::i18n::tr_args(
            "state.msg.automation_id_status_detail",
            &[
                (
                    "id",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(run.automation_id))),
                ),
                (
                    "status",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(run.status))),
                ),
                (
                    "detail",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(
                        &(if run.detail.is_empty() {
                            String::new()
                        } else {
                            format!(" · {}", shorten(&run.detail, 80))
                        }),
                    )),
                ),
            ],
        ))
    }

    /// Launch the prompt of a recorded run in its workspace; the caller records the outcome.
    fn dispatch_automation_run(
        &mut self,
        automation: &lumen_workspace::automations::Automation,
        run: &lumen_workspace::automations::AutomationRun,
    ) -> Result<(), String> {
        let workspace = PathBuf::from(lumen_workspace::automations::workspace_for_run(
            automation,
            &run.detail,
        ));
        if !workspace.is_dir() {
            return Err(crate::i18n::tr_args(
                "state.msg.automation_workspace_is_not_a_directory_path",
                &[(
                    "path",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(automation.workspace))),
                )],
            ));
        }
        let target = lumen_common::paths::canonicalize(&workspace).unwrap_or(workspace);
        // Another window owns that folder; two writers in one tree would collide.
        if target != self.ws.cwd && self.ws.windows.owner_of(&target).is_some() {
            return Err(crate::i18n::tr_args(
                "state.msg.automation_workspace_could_not_be_activated_path",
                &[(
                    "path",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(automation.workspace))),
                )],
            ));
        }
        if automation.agent.trim().is_empty() {
            self.start_background_automation_chat(&target, &automation.prompt)?;
        } else if !self.launch_agent_cli_in_background(
            &target,
            &automation.agent,
            &automation.prompt,
        ) {
            return Err(self.status.to_string());
        }
        // The run is watched through the folder's workspace card.
        self.remember_workspace(&target);
        Ok(())
    }

    /// A new chat working in `folder`, started without switching to it. Every refusal is checked
    /// first and returned: the turn start would report it in the chat on screen.
    fn start_background_automation_chat(
        &mut self,
        folder: &std::path::Path,
        prompt: &str,
    ) -> Result<(), String> {
        if !self.has_connection() {
            return Err(crate::i18n::tr("sidebar_home.connect.send_blocked"));
        }
        let Some(spec) = self
            .models
            .providers
            .find(&self.models.provider, &self.models.model)
        else {
            return Err(crate::i18n::tr(
                "korean.msg.no_model_selected_pick_a_model_from_the",
            ));
        };
        if !spec.available {
            return Err(crate::i18n::tr_with(
                "korean.msg.provider_unavailable",
                &[
                    ("a1", &spec.provider_label),
                    ("a2", &crate::error_text::localize(&spec.note)),
                ],
            ));
        }
        if self.refuse_new_turn("", Some(folder)) {
            return Err(self.status.to_string());
        }
        let index = self.new_background_session();
        if !self.start_remote_chat(index, prompt.trim().to_owned(), folder.to_path_buf()) {
            return Err(self.status.to_string());
        }
        Ok(())
    }

    /// Watch launched runs: once the agent that was seen working goes quiet, record the run as
    /// completed (or failed). True when a run row changed.
    fn observe_automation_runs(&mut self) -> bool {
        if self.automation.automation_inflight.is_empty() {
            return false;
        }
        let now = now_secs();
        let cards = self.workspace_list_view();
        let mut changed = false;
        let mut watched = std::mem::take(&mut self.automation.automation_inflight);
        watched.retain_mut(|run| {
            let age = now.saturating_sub(run.started_unix);
            if age > INFLIGHT_MAX_SECS || (!run.saw_activity && age > INFLIGHT_IDLE_GIVE_UP_SECS) {
                return false;
            }
            let Some(row) = cards
                .groups
                .iter()
                .flat_map(|group| group.rows.iter())
                .find(|row| row.path == run.workspace)
            else {
                return true;
            };
            let active = row.busy
                || row.needs_you
                || row.marks.iter().any(|mark| {
                    matches!(
                        mark.state,
                        AgentMarkState::Working | AgentMarkState::Waiting
                    )
                });
            if active {
                run.saw_activity = true;
                return true;
            }
            if !run.saw_activity {
                return true;
            }
            let failed = row
                .marks
                .iter()
                .any(|mark| mark.state == AgentMarkState::Failed);
            let status = if failed {
                RunStatus::Failed
            } else {
                RunStatus::Completed
            };
            let detail = if failed {
                "the agent reported a failure".to_owned()
            } else {
                run.detail.clone()
            };
            let _ = lumen_workspace::automations::record_outcome(
                &self.host.data_dir,
                &run.automation_id,
                run.started_unix,
                status,
                &detail,
            );
            changed = true;
            false
        });
        self.automation.automation_inflight = watched;
        changed
    }

    /// Apply a finished precheck job and watch launched runs; true when something changed.
    pub(super) fn poll_automation_job(&mut self) -> bool {
        let observed = self.observe_automation_runs();
        self.poll_automation_precheck() || observed
    }

    fn poll_automation_precheck(&mut self) -> bool {
        let Some((job, _)) = self.automation.automation_job.as_ref() else {
            return false;
        };
        let outcome = match job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(outcome) => outcome,
            JobPoll::Lost => Err(crate::i18n::tr(
                "state.msg.precheck_worker_stopped_unexpectedly",
            )),
        };
        let Some((_, automation)) = self.automation.automation_job.take() else {
            return false;
        };
        match self.finish_automation(&automation, outcome) {
            Ok(message) => self.status = StatusMessage::from(message),
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.automation_error_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ))
            }
        }
        true
    }

    pub(super) fn handle_automations_command(&mut self, rest: &str) {
        let trimmed = rest.trim();
        if trimmed.is_empty() || trimmed == "list" {
            self.list_automations();
            return;
        }
        let (sub, args) = trimmed
            .split_once(char::is_whitespace)
            .map(|(a, b)| (a, b.trim()))
            .unwrap_or((trimmed, ""));
        match sub {
            "add" => self.add_automation(args),
            "enable" | "on" => self.set_automation_enabled(args.trim(), true),
            "disable" | "off" => self.set_automation_enabled(args.trim(), false),
            "remove" | "rm" => {
                match lumen_workspace::automations::remove(
                    &mut self.automation.automations,
                    args.trim(),
                )
                .and_then(|()| lumen_workspace::automations::save(&self.automation.automations))
                {
                    Ok(()) => {
                        self.status = StatusMessage::success(crate::i18n::tr_args(
                            "state.msg.removed_automation_arg0",
                            &[(
                                "arg0",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(args.trim()))),
                            )],
                        ))
                    }
                    Err(err) => {
                        self.status = StatusMessage::error(crate::i18n::tr_args(
                            "state.msg.automation_error_err",
                            &[(
                                "err",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                            )],
                        ))
                    }
                }
            }
            "run" | "run-now" => match self.run_automation(args.trim()) {
                Ok(message) => self.status = StatusMessage::from(message),
                Err(err) => {
                    self.status = StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.automation_error_err",
                        &[(
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        )],
                    ))
                }
            },
            "history" => self.show_automation_history(),
            other => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.unknown_automate_subcommand_other_use_list_add_enable_di_fad9706",
                    &[(
                        "other",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&other)),
                    )],
                ));
            }
        }
    }

    fn list_automations(&mut self) {
        let mut out = Vec::new();
        if self.automation.automations.items.is_empty() {
            out.push(crate::i18n::tr(
                "korean.msg.no_automations_add_automate_add_name_sch",
            ));
        }
        for item in &self.automation.automations.items {
            out.push(format!(
                "{} · {} · {} · {} · {}{}",
                item.id,
                item.name,
                item.schedule,
                if item.enabled { "enabled" } else { "disabled" },
                item.workspace,
                if item.precheck.is_empty() {
                    String::new()
                } else {
                    format!(" · precheck: {}", shorten(&item.precheck, 40))
                }
            ));
        }
        self.push_system(out.join("\n"));
    }

    /// `/automate add <name> [--schedule S] [--workspace DIR] [--prompt TEXT] [--precheck CMD]`.
    fn add_automation(&mut self, args: &str) {
        let mut name = String::new();
        let mut schedule = String::new();
        let mut workspace = self.ws.cwd.to_string_lossy().into_owned();
        let mut prompt = String::new();
        let mut precheck = String::new();
        let mut fresh_worktree = false;
        let tokens = split_tokens(args);
        let mut tokens = tokens.iter();
        while let Some(token) = tokens.next() {
            match token.as_str() {
                "--schedule" => {
                    schedule = tokens.next().cloned().unwrap_or_default();
                }
                "--workspace" => {
                    workspace = tokens.next().cloned().unwrap_or_default();
                }
                "--prompt" => {
                    prompt = tokens.next().cloned().unwrap_or_default();
                }
                "--precheck" => {
                    precheck = tokens.next().cloned().unwrap_or_default();
                }
                "--fresh-worktree" | "--new-worktree" => {
                    fresh_worktree = true;
                }
                other if name.is_empty() => name = other.to_owned(),
                other => prompt = format!("{prompt} {other}").trim().to_owned(),
            }
        }
        let result = lumen_workspace::automations::add_with_options(
            &mut self.automation.automations,
            &name,
            &schedule,
            &workspace,
            &prompt,
            &precheck,
            fresh_worktree,
        );
        match result.and_then(|item| {
            lumen_workspace::automations::save(&self.automation.automations).map(|()| item)
        }) {
            Ok(item) => {
                self.status = StatusMessage::success(crate::i18n::tr_args(
                    "state.msg.added_automation_arg0_disabled",
                    &[(
                        "arg0",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(item.id))),
                    )],
                ));
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.automation_error_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ))
            }
        }
    }

    fn set_automation_enabled(&mut self, id: &str, enabled: bool) {
        match lumen_workspace::automations::set_enabled(
            &mut self.automation.automations,
            id,
            enabled,
        )
        .and_then(|()| lumen_workspace::automations::save(&self.automation.automations))
        {
            Ok(()) => {
                let verb = if enabled {
                    crate::i18n::tr("state.msg.enabled")
                } else {
                    crate::i18n::tr("settings.disabled_2")
                };
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "state.msg.verb_automation_id",
                    &[
                        (
                            "verb",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&verb)),
                        ),
                        ("id", crate::i18n::Arg::Str(&crate::i18n::display_arg(&id))),
                    ],
                ));
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.automation_error_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ))
            }
        }
    }

    fn show_automation_history(&mut self) {
        let runs = lumen_workspace::automations::history(&self.host.data_dir, 20);
        let lines: Vec<String> = runs
            .iter()
            .map(|run| {
                format!(
                    "{} · {} · {}",
                    run.automation_id,
                    run.status,
                    shorten(&run.detail, 80)
                )
            })
            .collect();
        let text = if lines.is_empty() {
            crate::i18n::tr("korean.msg.no_automation_runs")
        } else {
            lines.join("\n")
        };
        self.push_system(&text);
    }

    pub(super) fn poll_automations(&mut self) -> bool {
        let now = now_secs();
        if now == self.host.external.last_automation_check {
            return false;
        }
        self.host.external.last_automation_check = now;
        // One process per data directory runs automations; the others only show them.
        if !may_run_due(
            self.automation.automation_job.is_some(),
            self.runs_background_services(),
            lumen_common::safe_mode::active(),
        ) {
            return false;
        }
        let now_minute = now / 60;
        if self.host.external.automation_cursor_minute == 0 {
            self.host.external.automation_cursor_minute = now_minute.saturating_sub(1);
        }
        // Busy: keep the cursor so runs due meanwhile still fire shortly after, within the grace window.
        if self.busy() || self.active_agents() > 0 {
            return false;
        }
        let due = lumen_workspace::automations::due_automations_since(
            &self.automation.automations,
            self.host.external.automation_cursor_minute,
            now,
        );
        if let Some(id) = due.first().cloned() {
            match self.run_automation(&id) {
                Ok(message) => self.status = StatusMessage::from(message),
                Err(err) => {
                    self.status = StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.automation_error_err",
                        &[(
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        )],
                    ))
                }
            }
            return true;
        }
        self.host.external.automation_cursor_minute = now_minute;
        false
    }
}

/// Scheduled runs need the process that owns them, a free slot and a normal start.
const fn may_run_due(job_running: bool, owns_services: bool, safe_mode: bool) -> bool {
    !job_running && owns_services && !safe_mode
}

#[cfg(test)]
mod safe_mode_tests {
    #[test]
    fn safe_mode_starts_no_scheduled_automation() {
        assert!(super::may_run_due(false, true, false));
        assert!(!super::may_run_due(false, true, true));
    }
}
