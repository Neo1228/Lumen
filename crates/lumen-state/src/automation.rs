//! Automations: scheduling, running and the /automations command.

use std::fs;
use std::path::PathBuf;

use lumen_core::jobs::{Job, JobPoll};
use lumen_core::timeutil::now_secs;
use lumen_workspace::automations::RunStatus;

use crate::State;
use crate::status::StatusMessage;
use crate::util::{shorten, split_tokens};

impl State {
    pub fn toggle_automation_enabled(&mut self, id: &str) {
        let Some(item) = self.automations.items.iter().find(|item| item.id == id) else {
            return;
        };
        let next = !item.enabled;
        match lumen_workspace::automations::set_enabled(&mut self.automations, id, next)
            .and_then(|()| lumen_workspace::automations::save(&self.automations))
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
        match lumen_workspace::automations::remove(&mut self.automations, id)
            .and_then(|()| lumen_workspace::automations::save(&self.automations))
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
        if self.automation_job.is_some() {
            return Err(crate::i18n::tr(
                "state.msg.another_automation_is_still_running_its_precheck",
            ));
        }
        let automation = lumen_workspace::automations::begin_run(&self.automations, selector)?;
        if let Some(kind) = crate::workspaces::hidden_kind_for(
            &self.data_dir,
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
                &mut self.automations,
                &automation,
                status,
                &detail,
                &self.data_dir,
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
        self.automation_job = Some((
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
            &mut self.automations,
            automation,
            outcome,
            &self.data_dir,
            now,
        )?;
        if run.status == RunStatus::Ready {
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
            let target = fs::canonicalize(&workspace).unwrap_or(workspace);
            self.set_workspace(&target);
            if fs::canonicalize(&self.cwd).ok() != fs::canonicalize(&target).ok() {
                return Err(crate::i18n::tr_args(
                    "state.msg.automation_workspace_could_not_be_activated_path",
                    &[(
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(automation.workspace))),
                    )],
                ));
            }
            if !automation.agent.trim().is_empty() {
                if !self.launch_agent_cli_with(&automation.agent, None, Some(&automation.prompt)) {
                    return Err(self.status.to_string());
                }
            } else {
                self.new_session();
                self.draft = automation.prompt.clone();
                self.cursor = self.draft.len();
                self.submit();
            }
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

    /// Apply a finished precheck job; true when something changed.
    pub(super) fn poll_automation_job(&mut self) -> bool {
        let Some((job, _)) = self.automation_job.as_ref() else {
            return false;
        };
        let outcome = match job.poll() {
            JobPoll::Pending => return false,
            JobPoll::Done(outcome) => outcome,
            JobPoll::Lost => Err(crate::i18n::tr(
                "state.msg.precheck_worker_stopped_unexpectedly",
            )),
        };
        let Some((_, automation)) = self.automation_job.take() else {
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
                match lumen_workspace::automations::remove(&mut self.automations, args.trim())
                    .and_then(|()| lumen_workspace::automations::save(&self.automations))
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
        if self.automations.items.is_empty() {
            out.push("No automations. Add: /automate add <name> --schedule @daily --workspace <dir> --prompt <text>".to_owned());
        }
        for item in &self.automations.items {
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
        let mut workspace = self.cwd.to_string_lossy().into_owned();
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
            &mut self.automations,
            &name,
            &schedule,
            &workspace,
            &prompt,
            &precheck,
            fresh_worktree,
        );
        match result
            .and_then(|item| lumen_workspace::automations::save(&self.automations).map(|()| item))
        {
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
        match lumen_workspace::automations::set_enabled(&mut self.automations, id, enabled)
            .and_then(|()| lumen_workspace::automations::save(&self.automations))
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
        let runs = lumen_workspace::automations::history(&self.data_dir, 20);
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
            "No automation runs.".to_owned()
        } else {
            lines.join("\n")
        };
        self.push_system(&text);
    }

    pub(super) fn poll_automations(&mut self) -> bool {
        let now = now_secs();
        if now == self.external.last_automation_check {
            return false;
        }
        self.external.last_automation_check = now;
        if self.automation_job.is_some() {
            return false;
        }
        let now_minute = now / 60;
        if self.external.automation_cursor_minute == 0 {
            self.external.automation_cursor_minute = now_minute.saturating_sub(1);
        }
        // Busy: keep the cursor so runs due meanwhile still fire shortly after, within the grace window.
        if self.busy() || self.active_agents() > 0 {
            return false;
        }
        let due = lumen_workspace::automations::due_automations_since(
            &self.automations,
            self.external.automation_cursor_minute,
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
        self.external.automation_cursor_minute = now_minute;
        false
    }
}
