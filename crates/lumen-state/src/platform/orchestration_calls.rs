//! Orchestration methods of the IPC endpoint. The running app owns the engine so worker
//! results and scheduler state survive across calls; `lumen orchestrate` and MCP clients reach
//! the same store and engine through these methods.

use std::path::PathBuf;

use lumen_orchestration::actor::{Action, Actor, Caller};
use lumen_orchestration::model::{GateSpec, MessageKind, OrchestrationConfig, TaskSpec};
use lumen_orchestration::store::{RunSummary, Store};
use lumen_orchestration::{OrchestrationError, Outgoing};
use lumen_platform::ipc::RpcError;
use serde_json::{Value, json};

use super::ipc_calls::After;
use crate::State;

type Reply = Result<Value, RpcError>;

fn failed(err: OrchestrationError) -> RpcError {
    let code = match &err {
        OrchestrationError::NotFound(_) => "not_found",
        OrchestrationError::Invalid(_) => return RpcError::invalid(err.to_string()),
        OrchestrationError::Busy(_) => "busy",
        OrchestrationError::Newer(_) => "read_only",
        OrchestrationError::Untrusted(_) => "untrusted_folder",
        OrchestrationError::Refused(_) => "refused",
        OrchestrationError::Io { .. }
        | OrchestrationError::Full(_)
        | OrchestrationError::Corrupt(_) => "internal",
    };
    RpcError::new(code, err.to_string())
}

fn text_param<'a>(params: &'a Value, name: &str) -> Result<&'a str, RpcError> {
    params
        .get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| RpcError::invalid(format!("{name} is required")))
}

fn optional_text(params: &Value, name: &str) -> Option<String> {
    params
        .get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn resolve_run(state: &State, params: &Value) -> Result<String, RpcError> {
    if let Some(id) = optional_text(params, "run") {
        return Ok(id);
    }
    let dir = state.data_dir().to_path_buf();
    Store::new(&dir)
        .latest_run_id()
        .map_err(failed)?
        .ok_or_else(|| RpcError::new("not_found", "no orchestration runs yet"))
}

fn deps_param(params: &Value) -> Vec<String> {
    params
        .get("deps")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|dep| !dep.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn gate_specs(params: &Value, config: &OrchestrationConfig) -> Result<Vec<GateSpec>, RpcError> {
    let gate = optional_text(params, "gate").unwrap_or_default();
    match gate.to_ascii_lowercase().as_str() {
        "tests" | "test" => {
            let command = match params.get("test_cmd") {
                Some(Value::Array(items)) => items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
                Some(Value::String(raw)) => raw
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
                _ => config.test_command.clone(),
            };
            let command = if command.is_empty() {
                config.test_command.clone()
            } else {
                command
            };
            Ok(vec![GateSpec::Tests { command }])
        }
        "review" => Ok(vec![GateSpec::Review {
            prompt: optional_text(params, "review_prompt").unwrap_or_default(),
        }]),
        "none" | "" => Ok(Vec::new()),
        other => Err(RpcError::invalid(format!(
            "unknown gate '{other}' (tests, review or none)"
        ))),
    }
}

fn spec_param(params: &Value, config: &OrchestrationConfig) -> Result<TaskSpec, RpcError> {
    if let Some(spec) = params.get("spec")
        && !spec.is_null()
    {
        return serde_json::from_value::<TaskSpec>(spec.clone())
            .map_err(|err| RpcError::invalid(format!("spec: {err}")));
    }
    let id = text_param(params, "id")?.to_owned();
    let max_retries = params
        .get("retries")
        .and_then(Value::as_u64)
        .map(|raw| u32::try_from(raw).map_err(|_err| RpcError::invalid("retries is out of range")))
        .transpose()?;
    Ok(TaskSpec {
        id,
        title: optional_text(params, "title").unwrap_or_default(),
        prompt: optional_text(params, "prompt")
            .or_else(|| optional_text(params, "body"))
            .unwrap_or_default(),
        deps: deps_param(params),
        agent: optional_text(params, "agent").unwrap_or_default(),
        gates: gate_specs(params, config)?,
        max_retries,
        timeout_secs: params.get("timeout_secs").and_then(Value::as_u64),
    })
}

/// The reply to a recorded report, and what it leaves the window to do.
type Reported = (Reply, Option<Box<After>>);

/// A changed setting as the Settings page names it, with its new value.
fn change_line(name: &str, value: &str) -> String {
    let id = match name {
        "test_command" => "orchestration.settings_ask.test_command",
        "coordinator_agent" => "settings.orchestration_role_coordinator",
        "worker_agent" | "worker_kind" => "settings.orchestration_role_worker",
        "reviewer_agent" | "reviewer_kind" => "settings.orchestration_role_reviewer",
        "coordinator_approvals" => "settings.orchestration_approvals",
        "terminal_approvals" => "orchestration.settings_ask.terminal_approvals",
        "default_tests_gate" => "settings.orchestration_tests_gate",
        "default_review_gate" => "settings.orchestration_review_gate",
        "max_concurrent" => "settings.orchestration_concurrency",
        "max_agents" => "orchestration.settings.max_agents",
        "max_retries" => "settings.orchestration_retries",
        "max_worker_depth" => "settings.orchestration_depth",
        "budget_microusd" => "orchestration.settings.budget",
        "timeout_secs" => "settings.orchestration_timeout",
        _ => return format!("{name}: {}", lumen_core::visible::reveal(value)),
    };
    let shown = match (name, value) {
        ("budget_microusd" | "timeout_secs", "0") => {
            lumen_i18n::tr("orchestration.settings.budget_off")
        }
        ("budget_microusd", spent) => spent
            .parse()
            .map_or_else(|_| spent.to_owned(), lumen_core::pricing::usd),
        ("timeout_secs", secs) => format!("{secs}s"),
        (
            "coordinator_approvals"
            | "terminal_approvals"
            | "default_tests_gate"
            | "default_review_gate",
            state,
        ) => lumen_i18n::tr(if state == "on" {
            "settings.on"
        } else {
            "settings.off"
        }),
        (_, other) => lumen_core::visible::reveal(other).into_owned(),
    };
    format!("{}: {shown}", lumen_i18n::tr(id))
}

impl State {
    /// Run one `orchestration.*` IPC method; `None` for any other method.
    pub(crate) fn ipc_orchestration(&mut self, method: &str, params: &Value) -> Option<Reply> {
        if !method.starts_with("orchestration.") {
            return None;
        }
        if let Err(refusal) = self.orchestration_permit(method, params) {
            return Some(Err(refusal));
        }
        let reply = match method {
            "orchestration.list" => self.orchestration_list(),
            "orchestration.status" => self.orchestration_status(params),
            "orchestration.config" => self.orchestration_config_ipc(),
            "orchestration.configure" => self.orchestration_configure(params),
            "orchestration.start" => self.orchestration_start(params),
            "orchestration.add_task" => self.orchestration_add_task(params),
            "orchestration.send" => self.orchestration_send(params),
            "orchestration.inbox" => self.orchestration_inbox(params),
            "orchestration.done" => self.orchestration_done(params),
            "orchestration.gate" => self.orchestration_gate(params),
            "orchestration.tick" => self.orchestration_tick(params),
            "orchestration.recover" => self.orchestration_recover_ipc(params),
            "orchestration.cancel" => self.orchestration_cancel(params),
            "orchestration.retry" => self.orchestration_retry(params),
            _ => {
                return Some(Err(RpcError::new(
                    "not_implemented",
                    format!("{method} is not available in this build"),
                )));
            }
        };
        // The engine is the window's too: what the person starts nests under no agent.
        self.orchestration_engine().nest_under(None);
        if reply.is_ok() {
            self.note_feature("orchestration");
            self.orchestration_refresh();
        }
        Some(reply)
    }

    /// A call over this endpoint comes from the coordinator, or from the agent whose dispatch
    /// key it carries. It never comes from a person.
    fn orchestration_permit(&mut self, method: &str, params: &Value) -> Result<(), RpcError> {
        let text = |name| optional_text(params, name).unwrap_or_default();
        let (sender, agent, task) = (
            optional_text(params, "from").unwrap_or_else(|| "coordinator".to_owned()),
            optional_text(params, "agent").unwrap_or_else(|| text("to")),
            text("task"),
        );
        let action = match method {
            "orchestration.start" => Action::Start,
            "orchestration.send" => Action::Send { from: &sender },
            "orchestration.inbox" => Action::ReadInbox { agent: &agent },
            "orchestration.done" => Action::Report { task: &task },
            "orchestration.gate" => Action::Judge { task: &task },
            "orchestration.add_task" | "orchestration.cancel" | "orchestration.retry" => {
                Action::Change
            }
            "orchestration.tick" | "orchestration.recover" => Action::Drive,
            // What needs a person is asked in the window; an agent is refused here.
            "orchestration.configure" => Action::Configure { grants: false },
            // Reading the board and the settings changes nothing.
            _ => return Ok(()),
        };
        let run = match action {
            Action::Start | Action::Configure { .. } => None,
            _ => Some(resolve_run(self, params)?),
        };
        let caller = Caller::api(optional_text(params, "proof"));
        let engine = self.orchestration_engine();
        let actor = engine
            .allow(&caller, run.as_deref(), action)
            .map_err(failed)?;
        engine.nest_under(match actor {
            Actor::Agent(agent) => agent,
            _ => None,
        });
        // Nobody who calls over this endpoint is a person.
        engine.on_an_agents_behalf();
        Ok(())
    }

    fn orchestration_list(&self) -> Reply {
        let dir = self.data_dir().to_path_buf();
        let runs: Vec<RunSummary> = Store::new(&dir).list_runs().map_err(failed)?;
        Ok(json!({ "runs": runs }))
    }

    fn orchestration_status(&mut self, params: &Value) -> Reply {
        let run_id = resolve_run(self, params)?;
        let engine = self.orchestration_engine();
        engine.poll(&run_id).map_err(failed)?;
        let run = engine.run(&run_id).map_err(failed)?;
        Ok(json!(run))
    }

    fn orchestration_config_ipc(&mut self) -> Reply {
        let config = self.orchestration_engine().config().clone();
        Ok(json!(config))
    }

    fn orchestration_configure(&mut self, params: &Value) -> Reply {
        let value = params.get("config").unwrap_or(params);
        let mut config: OrchestrationConfig = serde_json::from_value(value.clone())
            .map_err(|err| RpcError::invalid(format!("config: {err}")))?;
        config.sanitize();
        let engine = self.orchestration_engine();
        engine.reload_config();
        let changes = engine.config().changes_for_a_person(&config);
        if !changes.is_empty() {
            return Err(self.ask_for_settings(&config, &changes));
        }
        self.orchestration_engine()
            .save_config(config.clone())
            .map_err(failed)?;
        Ok(json!(config))
    }

    /// The dialog that shows `changes` and saves `config`, as JSON, on a yes. Cancel is the
    /// default.
    fn open_confirm_orchestration_settings(
        &mut self,
        config: String,
        changes: &[(&'static str, String)],
    ) {
        let listed: Vec<String> = changes
            .iter()
            .map(|(name, value)| change_line(name, value))
            .collect();
        self.set_confirm(crate::ConfirmState {
            kind: crate::ConfirmKind::OrchestrationSettings { config },
            title: lumen_i18n::tr("orchestration.settings_ask.title"),
            body: lumen_i18n::tr_with(
                "orchestration.settings_ask.body",
                &[("changes", &listed.join("\n"))],
            ),
            confirm_label: lumen_i18n::tr("overlay.action.save"),
            destructive: false,
            input: None,
            input_cursor: 0,
            focus: crate::ConfirmFocus::Cancel,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }

    /// The person said yes to the settings another program asked for.
    pub(crate) fn save_confirmed_orchestration_settings(&mut self, config: &str) {
        let saved = serde_json::from_str::<OrchestrationConfig>(config)
            .map_err(|err| err.to_string())
            .and_then(|config| {
                self.orchestration_engine()
                    .save_config(config)
                    .map_err(|err| err.to_string())
            });
        if let Err(err) = saved {
            self.status = crate::status::StatusMessage::error(err);
        }
        self.orchestration_refresh();
    }

    /// Put the change to the person at the window; what the caller is told.
    fn ask_for_settings(
        &mut self,
        config: &OrchestrationConfig,
        changes: &[(&'static str, String)],
    ) -> RpcError {
        if self.app.overlay_dialogs.confirm.is_some() {
            return RpcError::new(
                "needs_person",
                "the Lumen window has a question open; try again once it is answered",
            );
        }
        let Ok(json) = serde_json::to_string(config) else {
            return RpcError::invalid("config cannot be written".to_owned());
        };
        self.open_confirm_orchestration_settings(json, changes);
        RpcError::new(
            "needs_person",
            "nothing changed yet: a person has to say yes in the Lumen window",
        )
    }

    fn orchestration_start(&mut self, params: &Value) -> Reply {
        let goal = optional_text(params, "goal").unwrap_or_default();
        let repo = optional_text(params, "repo").map(PathBuf::from);
        // The caller's folder; without one, the project open in the window. Never the folder the
        // app process happened to start in.
        let folder =
            optional_text(params, "workspace").map_or_else(|| self.ws.cwd.clone(), PathBuf::from);
        let base = optional_text(params, "base");
        let depth = params
            .get("depth")
            .and_then(Value::as_u64)
            .map_or(Ok(0u32), |raw| {
                u32::try_from(raw).map_err(|_err| RpcError::invalid("depth is out of range"))
            })?;
        let engine = self.orchestration_engine();
        let config = engine.config().clone();
        let specs = if let Some(text) = params.get("plan_text").and_then(Value::as_str) {
            Some(
                lumen_orchestration::decompose::parse_plan(text, &config)
                    .map_err(RpcError::invalid)?,
            )
        } else if let Some(plan) = params.get("plan").filter(|value| !value.is_null()) {
            Some(
                lumen_orchestration::decompose::parse_plan(&plan.to_string(), &config)
                    .map_err(RpcError::invalid)?,
            )
        } else {
            None
        };
        let run = if let Some(specs) = specs {
            let goal = if goal.is_empty() {
                "Orchestrated plan".to_owned()
            } else {
                goal
            };
            let workspace = repo.clone().unwrap_or_else(|| folder.clone());
            engine
                .start_planned(
                    &goal,
                    repo.as_deref(),
                    base.as_deref(),
                    specs,
                    workspace,
                    depth,
                )
                .map_err(failed)?
        } else {
            if goal.is_empty() {
                return Err(RpcError::invalid("goal is required"));
            }
            engine
                .start_in(
                    &goal,
                    repo.as_deref(),
                    Some(&folder),
                    base.as_deref(),
                    None,
                    depth,
                )
                .map_err(failed)?
        };
        self.orchestration_drive(&run.meta.id);
        Ok(json!(run))
    }

    fn orchestration_add_task(&mut self, params: &Value) -> Reply {
        let run_id = resolve_run(self, params)?;
        let engine = self.orchestration_engine();
        let config = engine.config().clone();
        let spec = spec_param(params, &config)?;
        let task = engine.add_task(&run_id, spec).map_err(failed)?;
        self.orchestration_drive(&run_id);
        Ok(json!(task))
    }

    fn orchestration_send(&mut self, params: &Value) -> Reply {
        let run_id = resolve_run(self, params)?;
        let from = optional_text(params, "from").unwrap_or_else(|| "coordinator".to_owned());
        let to = text_param(params, "to")?.to_owned();
        let kind = MessageKind::parse(&optional_text(params, "kind").unwrap_or_default());
        let subject = optional_text(params, "subject").unwrap_or_default();
        let body = optional_text(params, "body").unwrap_or_default();
        let task = optional_text(params, "task");
        let reply_to = optional_text(params, "reply_to");
        let key = optional_text(params, "key");
        let mail = Outgoing {
            from: &from,
            to: &to,
            kind,
            subject: &subject,
            body: &body,
            task_id: task.as_deref(),
            reply_to: reply_to.as_deref(),
            key: key.as_deref(),
        };
        let message = self
            .orchestration_engine()
            .post(&run_id, mail)
            .map_err(failed)?;
        Ok(json!(message))
    }

    fn orchestration_inbox(&mut self, params: &Value) -> Reply {
        let run_id = resolve_run(self, params)?;
        let agent = optional_text(params, "agent")
            .or_else(|| optional_text(params, "to"))
            .ok_or_else(|| RpcError::invalid("agent is required"))?;
        let peek = params.get("peek").and_then(Value::as_bool).unwrap_or(false);
        let messages = self
            .orchestration_engine()
            .inbox(&run_id, &agent, peek)
            .map_err(failed)?;
        Ok(json!({ "messages": messages }))
    }

    fn orchestration_done(&mut self, params: &Value) -> Reply {
        let (reply, after) = (self.done_work(params)?)();
        if let Some(after) = after {
            after(self);
        }
        reply
    }

    /// A report over the endpoint, to be recorded on a worker.
    pub(crate) fn orchestration_done_job(
        &mut self,
        params: &Value,
    ) -> Result<impl FnOnce() -> Reported + Send + use<>, RpcError> {
        self.orchestration_permit("orchestration.done", params)?;
        self.orchestration_engine().nest_under(None);
        self.done_work(params)
    }

    fn done_work(
        &mut self,
        params: &Value,
    ) -> Result<impl FnOnce() -> Reported + Send + use<>, RpcError> {
        let run_id = resolve_run(self, params)?;
        let task = text_param(params, "task")?.to_owned();
        let ok = match params.get("ok").and_then(Value::as_bool) {
            Some(ok) => ok,
            None => !matches!(
                optional_text(params, "status")
                    .unwrap_or_else(|| "ok".to_owned())
                    .to_ascii_lowercase()
                    .as_str(),
                "failed" | "fail" | "error"
            ),
        };
        let summary = optional_text(params, "summary").or_else(|| optional_text(params, "body"));
        let dispatch = optional_text(params, "dispatch");
        let dir = self.data_dir().to_path_buf();
        Ok(move || {
            let recorded = lumen_orchestration::Orchestrator::open(&dir).record_done_from(
                &run_id,
                &task,
                dispatch.as_deref(),
                ok,
                summary.as_deref(),
            );
            match recorded {
                Err(err) => (Err(failed(err)), None),
                Ok((run, next)) => {
                    let after: Box<After> = Box::new(move |state: &mut State| {
                        // A tests gate would outlast the caller and freeze the window.
                        if let Some(next) = next {
                            state.orchestration_reported(next);
                        }
                        state.note_feature("orchestration");
                        state.orchestration_refresh();
                    });
                    (Ok(json!(run)), Some(after))
                }
            }
        })
    }

    fn orchestration_gate(&mut self, params: &Value) -> Reply {
        let run_id = resolve_run(self, params)?;
        let task = text_param(params, "task")?.to_owned();
        let approved = params
            .get("approved")
            .and_then(Value::as_bool)
            .ok_or_else(|| RpcError::invalid("approved must be true or false"))?;
        let note = optional_text(params, "note");
        let (run, next) = self
            .orchestration_engine()
            .record_gate(&run_id, &task, approved, note.as_deref())
            .map_err(failed)?;
        if let Some(next) = next {
            self.orchestration_resume(next);
        }
        Ok(json!(run))
    }

    /// A tick dispatches agents, creating worktrees, so the run's background scheduler does it;
    /// the reply reports where the run stands now.
    fn orchestration_tick(&mut self, params: &Value) -> Reply {
        let run_id = resolve_run(self, params)?;
        let run = self.orchestration_engine().run(&run_id).map_err(failed)?;
        self.orchestration_drive(&run_id);
        Ok(json!({ "run": run, "dispatched": [], "finished": [] }))
    }

    fn orchestration_recover_ipc(&mut self, params: &Value) -> Reply {
        let run_id = resolve_run(self, params)?;
        let run = self.orchestration_engine().run(&run_id).map_err(failed)?;
        // A run this app drives is live: there is nothing to recover. Otherwise the recovery
        // runs in the background, and the reply names what it works on.
        let mut requeued: Vec<&str> = Vec::new();
        if !self.orchestration_driving(&run_id) && !Store::new(self.data_dir()).driver_held(&run_id)
        {
            requeued = run
                .tasks
                .iter()
                .filter(|task| {
                    task.blocked.is_some()
                        || task.gate_run.is_some()
                        || task.not_before.is_some()
                        || task.dispatches.iter().any(|dispatch| {
                            dispatch.status == lumen_orchestration::DispatchStatus::Running
                        })
                })
                .map(|task| task.id.as_str())
                .collect();
            self.orchestration_start_resume(&run_id);
        }
        Ok(json!({ "run": run, "requeued": requeued }))
    }

    fn orchestration_retry(&mut self, params: &Value) -> Reply {
        let run_id = resolve_run(self, params)?;
        let task = text_param(params, "task")?.to_owned();
        let run = self
            .orchestration_engine()
            .retry(&run_id, &task)
            .map_err(failed)?;
        self.orchestration_drive(&run_id);
        Ok(json!(run))
    }

    fn orchestration_cancel(&mut self, params: &Value) -> Reply {
        let run_id = resolve_run(self, params)?;
        let task = optional_text(params, "task");
        let run = self
            .orchestration_engine()
            .cancel(&run_id, task.as_deref())
            .map_err(failed)?;
        Ok(json!(run))
    }
}
