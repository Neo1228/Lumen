//! Subagent runs: spawning, polling, cancelling and the worker sheet.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;

use lumen_core::session::ToolStatus;
use lumen_provider::{ChatEvent, ChatRequest, HarnessMode};

use crate::State;
use crate::chat::{TurnPrep, spawn_chat_turn};
use crate::plugins::plugin_mcp_servers;
use crate::status::StatusMessage;
use crate::util::{shorten, truncate_output};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentRole {
    Scout,
    Reviewer,
    Worker,
    Tester,
}

impl AgentRole {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw
            .trim()
            .trim_end_matches(':')
            .to_ascii_lowercase()
            .as_str()
        {
            "scout" | "explore" | "research" | "plan" => Some(AgentRole::Scout),
            "review" | "reviewer" | "audit" => Some(AgentRole::Reviewer),
            "worker" | "code" | "build" => Some(AgentRole::Worker),
            "test" | "tester" | "verify" | "qa" => Some(AgentRole::Tester),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AgentRole::Scout => "Scout",
            AgentRole::Reviewer => "Reviewer",
            AgentRole::Worker => "Worker",
            AgentRole::Tester => "Tester",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            AgentRole::Scout => "S",
            AgentRole::Reviewer => "R",
            AgentRole::Worker => "W",
            AgentRole::Tester => "T",
        }
    }

    pub(crate) fn read_only(self) -> bool {
        matches!(self, AgentRole::Scout | AgentRole::Reviewer)
    }

    fn system_prompt(self) -> &'static str {
        match self {
            AgentRole::Scout => {
                "You are Scout, a read-only codebase research subagent. Inspect files and report concise, concrete findings with file paths. Do not edit files or run mutating commands."
            }
            AgentRole::Reviewer => {
                "You are Reviewer, a read-only review subagent. Find bugs, regressions, risky assumptions, and missing tests. Return prioritized findings with file paths and minimal fixes."
            }
            AgentRole::Worker => {
                "You are Worker, a focused implementation subagent. Make minimal workspace changes, verify them when possible, and report exact files changed, commands run, and remaining risks."
            }
            AgentRole::Tester => {
                "You are Tester, a verification subagent. Run targeted checks and tests, capture evidence, and report failures or gaps clearly. Avoid unrelated edits."
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    Running,
    Done,
    Failed,
    Cancelled,
}

impl RunState {
    pub fn is_active(self) -> bool {
        matches!(self, RunState::Running)
    }

    pub fn label(self) -> &'static str {
        match self {
            RunState::Running => "running",
            RunState::Done => "done",
            RunState::Failed => "failed",
            RunState::Cancelled => "stopped",
        }
    }
}

#[derive(Debug)]
pub struct AgentRun {
    pub id: u32,
    pub role: AgentRole,
    pub title: String,
    pub(crate) prompt: String,
    pub status: RunState,
    pub detail: String,
    pub output: String,
    pub tokens: u64,
    pub(crate) cost_usd: f64,
    pub(crate) elapsed_secs: u32,
    pub(super) rx: Option<Receiver<ChatEvent>>,
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) started: Instant,
    pub(super) finished_secs: Option<u32>,
    /// The folder this run may change, while it runs; `None` when it only reads.
    pub(crate) writes_in: Option<std::path::PathBuf>,
}

impl AgentRun {
    pub fn elapsed(&self) -> u32 {
        self.finished_secs
            .unwrap_or_else(|| self.started.elapsed().as_secs() as u32)
    }
}

/// Most subagents that may run at once.
pub(super) const MAX_ACTIVE_AGENTS: usize = 8;

/// Finished subagent runs kept for the worker sheet before the oldest are dropped.
pub(super) const MAX_FINISHED_AGENTS: usize = 40;

/// Characters of subagent output kept per run.
const AGENT_OUTPUT_CAP: usize = 65_536;

fn apply_agent_event(run: &mut AgentRun, event: ChatEvent) -> bool {
    match event {
        ChatEvent::Status(status) => {
            run.detail = status;
            false
        }
        ChatEvent::Thought(_) => {
            run.detail = "Thinking…".into();
            false
        }
        ChatEvent::Delta(delta) => {
            if run.output.len() < AGENT_OUTPUT_CAP {
                run.output.push_str(&delta);
            }
            run.detail = "Streaming…".into();
            false
        }
        ChatEvent::Tool(tool) if tool.name == lumen_provider::SUBAGENT_BUDGET => {
            run.detail = lumen_i18n::tr("chat_agents.subagent.budget_stopped");
            false
        }
        // Its subagents' spend arrives as usage events too.
        ChatEvent::Tool(tool) if tool.name == lumen_provider::SUBAGENT_USAGE => false,
        ChatEvent::Tool(tool) => {
            let target = lumen_core::session::tool_target(&tool.name, &tool.detail);
            run.detail = format!("{} {target:.36} · {}", tool.name, tool.status);
            false
        }
        ChatEvent::FileChange(_)
        | ChatEvent::CacheWrite { .. }
        | ChatEvent::Compacted { .. }
        | ChatEvent::ToolRound(_)
        | ChatEvent::ResponseHeaders(_)
        // Kept in the agent's chat by the caller.
        | ChatEvent::AutoApproved { .. } => false,
        // A spawned agent's cache misses are not part of a chat's usage.
        ChatEvent::CacheBreak { .. } => false,
        ChatEvent::Usage {
            input_tokens,
            output_tokens,
            cost_usd,
            ..
        }
        | ChatEvent::RoutedUsage {
            input_tokens,
            output_tokens,
            cost_usd,
            ..
        } => {
            run.tokens = run
                .tokens
                .saturating_add(input_tokens.saturating_add(output_tokens));
            run.cost_usd += cost_usd;
            false
        }
        ChatEvent::Done { text } => {
            if run.output.trim().is_empty() && !text.is_empty() {
                run.output = text;
            }
            if run.output.trim().is_empty() {
                run.output = lumen_i18n::tr("korean.msg.empty_response");
            }
            run.status = RunState::Done;
            if run.detail != lumen_i18n::tr("chat_agents.subagent.budget_stopped") {
                run.detail = "Completed".into();
            }
            let elapsed = run.started.elapsed().as_secs() as u32;
            run.elapsed_secs = elapsed;
            run.finished_secs = Some(elapsed);
            true
        }
        ChatEvent::Error(error) => {
            let error = lumen_i18n::error_text::localize(&error.message);
            let shown = lumen_i18n::tr_args(
                "state.msg.error_arg0",
                &[("arg0", lumen_i18n::Arg::Str(&error))],
            );
            if run.output.trim().is_empty() {
                run.output = shown;
            } else {
                run.output.push_str("\n\n");
                run.output.push_str(&shown);
            }
            run.status = RunState::Failed;
            run.detail = shorten(&error, 60);
            let elapsed = run.started.elapsed().as_secs() as u32;
            run.elapsed_secs = elapsed;
            run.finished_secs = Some(elapsed);
            true
        }
    }
}

pub(super) fn parse_agent_command(rest: &str) -> (AgentRole, String) {
    let rest = rest.trim();
    let mut parts = rest.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or("");
    let remaining = parts.next().unwrap_or("").trim();
    if let Some(role) = AgentRole::parse(first) {
        return (role, remaining.to_owned());
    }
    (AgentRole::Scout, rest.to_owned())
}

impl State {
    pub fn active_agents(&self) -> usize {
        self.fleet
            .agents
            .iter()
            .filter(|run| run.status.is_active())
            .count()
    }

    pub fn is_active(&self) -> bool {
        self.busy() || self.active_agents() > 0
    }

    pub fn selected_run(&self) -> Option<&AgentRun> {
        let id = self.fleet.selected_agent?;
        self.fleet.agents.iter().find(|run| run.id == id)
    }

    /// The provider and model a new agent runs on; `None` after saying why there is none.
    fn agent_model(&mut self, role: AgentRole) -> Option<(String, String)> {
        let Some(spec) = self
            .models
            .providers
            .find(&self.models.provider, &self.models.model)
        else {
            self.status =
                StatusMessage::error(lumen_i18n::tr("state.msg.no_model_selected_for_agent"));
            return None;
        };
        if spec.available {
            return Some((spec.provider.clone(), spec.id.clone()));
        }
        let why = lumen_i18n::error_text::localize(&spec.note);
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.provider_unavailable_for_arg0_arg1",
            &[
                (
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(role.label()))),
                ),
                ("arg1", lumen_i18n::Arg::Str(&why)),
            ],
        ));
        None
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one agent-launch flow: validate, pick provider, spawn and record; splitting hides the shared state checks"
    )]
    pub(super) fn spawn_agent(&mut self, role: AgentRole, prompt: &str) -> Option<u32> {
        let prompt = prompt.trim();
        if prompt.is_empty() {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.usage_spawn_role_prompt"));
            return None;
        }
        if self.active_agents() >= MAX_ACTIVE_AGENTS {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.too_many_running_agents_max_active_agents_stop_one_with_79cc074",
                &[(
                    "MAX_ACTIVE_AGENTS",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&MAX_ACTIVE_AGENTS)),
                )],
            ));
            return None;
        }
        let (provider, model) = self.agent_model(role)?;
        let effort = self.models.effort;
        let mode = if role.read_only() {
            HarnessMode::Plan
        } else {
            self.models.mode
        };
        let cwd = self.ws.cwd.clone();
        let chat = self.active_session_id();
        let writes_in = (mode != HarnessMode::Plan)
            .then(|| lumen_common::paths::canonicalize(&cwd).unwrap_or_else(|_| cwd.clone()));
        if let Some(other) = writes_in
            .as_deref()
            .and_then(|folder| self.folder_writer(folder, &chat))
        {
            let title = shorten(self.chats.chat_title(&other).unwrap_or_default(), 42);
            self.status = StatusMessage::info(lumen_i18n::tr_args(
                "state.msg.agent_folder_busy",
                &[("title", lumen_i18n::Arg::Str(&title))],
            ));
            return None;
        }
        let base_system = format!(
            "{} Working directory: {}. Harness mode: {}. Never reveal or request secrets.{}",
            role.system_prompt(),
            cwd.display(),
            mode.label(),
            self.task_prompt_section(&cwd)
        );
        // Instructions, skills and `@file` attachments are read and hashed on the run's thread.
        let prep = TurnPrep {
            models: crate::model_routing::TurnModels {
                routing: self.turn_routing(&provider),
                side: None,
            },
            base_system,
            prompt: prompt.to_owned(),
            cwd: cwd.clone(),
            images: Vec::new(),
            disabled_skills: self.disabled_skill_paths(),
            pins: self.content_pins(),
            compaction: None,
        };
        let id = self.fleet.next_run_id();
        let cancel = Arc::new(AtomicBool::new(false));
        let providers = Arc::clone(&self.models.providers);
        let approval = self.approval_hook(crate::approvals::Owner::Agent(id));
        let approval = self.with_saved_rules(approval, &provider, &cwd);
        let request = ChatRequest {
            provider,
            model,
            effort,
            mode,
            extra_roots: self.task_extra_roots(&cwd),
            cwd,
            system: String::new(),
            messages: Vec::new(),
            cancel: Arc::clone(&cancel),
            approval,
            mcp_servers: plugin_mcp_servers(&self.ext.plugins),
            budget: self.agent_run_token_budget(),
            agent_session: None,
            diagnostics: Some(self.diagnostics_hook()),
            side: false,
            env: Default::default(),
        };
        self.chat
            .evidence
            .evidence_agent_started(id, &request.model);
        self.note_agent_model(id, &request.provider, &request.model);
        let rx = spawn_chat_turn(providers, request, prep);
        let title = shorten(prompt.lines().next().unwrap_or(prompt), 42);
        let session_id = self
            .active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        self.fleet.agents.push(AgentRun {
            id,
            role,
            title,
            prompt: prompt.to_owned(),
            status: RunState::Running,
            detail: "Starting…".into(),
            output: String::new(),
            tokens: 0,
            cost_usd: 0.0,
            elapsed_secs: 0,
            rx: Some(rx),
            cancel,
            started: Instant::now(),
            finished_secs: None,
            writes_in,
        });
        self.fleet.bind_chat(id, session_id);
        self.fleet.bind_folder(id, self.ws.cwd.clone());
        self.prune_finished_agents();
        self.fleet.selected_agent = Some(id);
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.arg0_arg1_running_arg2",
            &[
                (
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(role.label()))),
                ),
                ("arg1", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&id))),
                (
                    "arg2",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(shorten(prompt, 36)))),
                ),
            ],
        ));
        Some(id)
    }

    /// Keep the run history bounded: drop the oldest finished runs past the cap.
    pub(super) fn prune_finished_agents(&mut self) {
        let finished = self
            .fleet
            .agents
            .iter()
            .filter(|run| !run.status.is_active())
            .count();
        let mut excess = finished.saturating_sub(MAX_FINISHED_AGENTS);
        if excess == 0 {
            return;
        }
        self.fleet.agents.retain(|run| {
            if excess > 0 && !run.status.is_active() {
                excess -= 1;
                false
            } else {
                true
            }
        });
        if self
            .fleet
            .selected_agent
            .is_some_and(|id| !self.fleet.agents.iter().any(|run| run.id == id))
        {
            self.fleet.selected_agent = None;
        }
    }

    pub fn cancel_agent(&mut self, id: u32) -> bool {
        let Some(index) = self.fleet.agents.iter().position(|run| run.id == id) else {
            return false;
        };
        let run = &mut self.fleet.agents[index];
        if !run.status.is_active() {
            return false;
        }
        run.cancel.store(true, Ordering::SeqCst);
        self.chat
            .approval
            .gate
            .deny_owner(crate::approvals::Owner::Agent(id));
        self.chat.approval.last_pending = self.chat.approval.gate.pending_count();
        run.status = RunState::Cancelled;
        run.detail = "Stopped".into();
        run.rx = None;
        let elapsed = run.started.elapsed().as_secs() as u32;
        run.elapsed_secs = elapsed;
        run.finished_secs = Some(elapsed);
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.arg0_arg1_stopped",
            &[
                (
                    "arg0",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(run.role.label()))),
                ),
                (
                    "arg1",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&(run.id))),
                ),
            ],
        ));
        self.fleet.unbind_run(id);
        true
    }

    /// Stop the running subagents of chat `session`; those of a chat that is gone go too.
    pub(super) fn cancel_chat_agents(&mut self, session: &str) {
        let active: Vec<u32> = self
            .fleet
            .agents
            .iter()
            .filter(|run| run.status.is_active())
            .filter(|run| {
                self.fleet.chat_of(run.id).is_none_or(|chat| {
                    chat == session || self.chats.session_position(chat).is_none()
                })
            })
            .map(|run| run.id)
            .collect();
        for id in active {
            self.cancel_agent(id);
        }
    }

    fn clear_finished_agents(&mut self) {
        self.fleet.drop_finished_runs();
        if let Some(id) = self.fleet.selected_agent
            && !self.fleet.agents.iter().any(|run| run.id == id)
        {
            self.fleet.selected_agent = self.fleet.agents.last().map(|run| run.id);
        }
    }

    fn agent_summary(&self) -> String {
        if self.fleet.agents.is_empty() {
            return lumen_i18n::tr("korean.msg.no_agents_running_use_spawn_scout_review");
        }
        self.fleet
            .agents
            .iter()
            .map(|run| {
                format!(
                    "#{} {} [{}] {} · {}s · {} tok · ${:.3} — {} ({})",
                    run.id,
                    run.role.label(),
                    run.status.label(),
                    shorten(&run.title, 44),
                    run.elapsed(),
                    run.tokens,
                    run.cost_usd,
                    shorten(&run.detail, 48),
                    shorten(&run.output.replace('\n', " "), 80)
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Queue a spawned agent's auto-approved call for the list in its chat, where the calls its
    /// hook approved are already kept.
    fn note_agent_auto_approved(&self, id: u32, event: &ChatEvent) {
        if let ChatEvent::AutoApproved { tool, detail, by } = event {
            self.chat.approval.gate.note_auto(
                Some(crate::approvals::Owner::Agent(id)),
                None,
                &lumen_provider::ApprovalRequest::tool(tool, detail.clone()),
                by,
            );
        }
    }

    fn commit_finished_agent_checkpoints(&mut self) {
        let agents = &self.fleet.agents;
        self.chat.checkpoints.commit_agents(|id| {
            !agents
                .iter()
                .any(|run| run.id == id && run.status.is_active())
        });
    }

    pub(super) fn poll_agents(&mut self) -> bool {
        self.commit_finished_agent_checkpoints();
        if self.fleet.agents.is_empty() {
            return false;
        }
        let mut changed = false;
        // A run that reached a terminal state this poll: `(id, title, body, final state)`.
        let mut completed: Vec<(u32, String, String, RunState)> = Vec::new();
        for index in 0..self.fleet.agents.len() {
            let Some(rx) = self.fleet.agents[index].rx.take() else {
                continue;
            };
            let mut finished = false;
            loop {
                match rx.try_recv() {
                    Ok(event) => {
                        self.evidence_agent_event(self.fleet.agents[index].id, &event);
                        if let ChatEvent::FileChange(change) = &event {
                            let change = change.clone();
                            self.record_agent_change(self.fleet.agents[index].id, change);
                            changed = true;
                            continue;
                        }
                        if let ChatEvent::ResponseHeaders(headers) = &event {
                            let headers = headers.clone();
                            self.record_provider_headers(headers);
                            changed = true;
                            continue;
                        }
                        self.note_agent_auto_approved(self.fleet.agents[index].id, &event);
                        if let ChatEvent::Tool(tool) = &event
                            && tool.status == ToolStatus::Done
                            && tool.kind() == lumen_provider::ToolKind::Edit
                        {
                            self.code.diag.auto_pending = true;
                        }
                        let event = self.count_agent_spend(self.fleet.agents[index].id, event);
                        let terminal = apply_agent_event(&mut self.fleet.agents[index], event);
                        changed = true;
                        if terminal {
                            let run = &self.fleet.agents[index];
                            let title =
                                format!("{} #{} {}", run.role.label(), run.id, run.status.label());
                            let body = shorten(&run.output, 120);
                            completed.push((run.id, title, body, run.status));
                            finished = true;
                            break;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        if self.fleet.agents[index].status.is_active() {
                            let run = &mut self.fleet.agents[index];
                            run.status = RunState::Failed;
                            run.detail = lumen_i18n::tr("korean.msg.provider_disconnected");
                            if run.output.trim().is_empty() {
                                run.output = lumen_i18n::tr("korean.msg.provider_disconnected");
                            }
                            let elapsed = run.started.elapsed().as_secs() as u32;
                            run.elapsed_secs = elapsed;
                            run.finished_secs = Some(elapsed);
                            let title = format!("{} #{} Failed", run.role.label(), run.id);
                            let body = lumen_i18n::tr("korean.msg.provider_disconnected");
                            completed.push((run.id, title, body, RunState::Failed));
                            finished = true;
                            changed = true;
                        }
                        break;
                    }
                }
            }
            let run = &mut self.fleet.agents[index];
            if !finished && run.status.is_active() {
                let elapsed = run.elapsed();
                if elapsed != run.elapsed_secs {
                    run.elapsed_secs = elapsed;
                    changed = true;
                }
                run.rx = Some(rx);
            } else {
                run.rx = None;
            }
        }
        if !completed.is_empty() {
            self.commit_finished_agent_checkpoints();
            for (agent_id, ..) in &completed {
                self.finish_review(*agent_id);
            }
            let active_id = self
                .active_session()
                .map(|session| session.id.clone())
                .unwrap_or_default();
            for (agent_id, title, body, status) in completed {
                let origin = self.fleet.take_chat(agent_id).unwrap_or_default();
                let origin_cwd = self
                    .fleet
                    .take_folder(agent_id)
                    .unwrap_or_else(|| self.ws.cwd.clone());
                if status == RunState::Cancelled {
                    continue;
                }
                let session_id = if !origin.is_empty()
                    && self
                        .chats
                        .sessions
                        .iter()
                        .any(|session| session.id == origin)
                {
                    origin
                } else {
                    active_id.clone()
                };
                self.complete_attention_in(&session_id, &origin_cwd, &title, &body, "agent");
            }
            self.save();
        }
        changed
    }

    pub(super) fn handle_agents_command(&mut self, rest: &str) {
        let rest = rest.trim();
        if rest.is_empty() || rest == "list" {
            self.push_system(self.agent_summary());
            return;
        }
        if rest == "clear" {
            self.clear_finished_agents();
            self.status =
                StatusMessage::success(lumen_i18n::tr("state.msg.cleared_finished_agents"));
            return;
        }
        let mut parts = rest.split_whitespace();
        let action = parts.next().unwrap_or("");
        match action {
            "stop" => {
                let Some(id) = parts.next().and_then(|v| v.parse::<u32>().ok()) else {
                    self.push_system(lumen_i18n::tr("korean.msg.usage_agents_stop_id"));
                    return;
                };
                if self.cancel_agent(id) {
                    self.push_system(lumen_i18n::tr_with(
                        "korean.msg.stopped_agent",
                        &[("id", &id)],
                    ));
                } else {
                    self.push_system(lumen_i18n::tr_with(
                        "korean.msg.agent_is_not_running",
                        &[("id", &id)],
                    ));
                }
            }
            "show" => {
                let Some(id) = parts.next().and_then(|v| v.parse::<u32>().ok()) else {
                    self.push_system(lumen_i18n::tr("korean.msg.usage_agents_show_id"));
                    return;
                };
                if let Some(run) = self.fleet.agents.iter().find(|run| run.id == id) {
                    self.push_system(format!(
                        "#{} {} [{}] {} · {} tok · ${:.3}\nPrompt: {}\n{}",
                        run.id,
                        run.role.label(),
                        run.status.label(),
                        shorten(&run.title, 52),
                        run.tokens,
                        run.cost_usd,
                        shorten(&run.prompt, 160),
                        truncate_output(&run.output, 4000)
                    ));
                } else {
                    self.push_system(lumen_i18n::tr_with("korean.msg.no_agent", &[("id", &id)]));
                }
            }
            other => {
                if let Ok(id) = other.parse::<u32>() {
                    self.handle_agents_command(&format!("show {id}"));
                } else {
                    self.push_system("Usage: /agents [list|show <id>|stop <id>|clear]");
                }
            }
        }
    }

    pub(super) fn max_worker_sheet_scroll(&self) -> f32 {
        let Some(id) = self.fleet.worker_sheet else {
            return 0.0;
        };
        let Some(run) = self.fleet.agents.iter().find(|run| run.id == id) else {
            return 0.0;
        };
        let (content, view) = self.fleet.worker_sheet_metrics.get();
        if content > 0.0 {
            return (content - view).max(0.0);
        }
        let rows: usize = run
            .output
            .lines()
            .map(|line| line.chars().count().div_ceil(40).max(1))
            .sum();
        (rows.max(1) as f32 * 20.0).max(0.0)
    }

    /// Report the worker sheet's measured output height and visible height (call each frame
    /// from the view); wheel scrolling then clamps to `content_h - view_h` instead of an estimate.
    pub fn set_worker_sheet_content_height(&self, content_h: f32, view_h: f32) {
        if content_h.is_finite() && view_h.is_finite() {
            self.fleet
                .worker_sheet_metrics
                .set((content_h.max(0.0), view_h.max(0.0)));
        }
    }

    pub fn open_worker_sheet(&mut self, id: u32) {
        self.fleet.worker_sheet = Some(id);
        self.fleet.worker_sheet_metrics.set((0.0, 0.0));
        self.fleet.worker_sheet_scroll = 0.0;
        self.fleet.selected_agent = Some(id);
    }

    pub fn close_worker_sheet(&mut self) {
        self.fleet.worker_sheet = None;
        self.fleet.worker_sheet_metrics.set((0.0, 0.0));
        self.fleet.worker_sheet_scroll = 0.0;
    }
}
