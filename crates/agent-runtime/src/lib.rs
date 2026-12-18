//! Local execution core for the Lumen agent platform.
//!
//! A headless harness proposes a tool call; the platform evaluates policy, enforces the sandbox boundary, asks for approval when required, records a trace and an exact cost, and keeps the run recoverable. No provider or network is contacted by this local harness.
//!
//! See the [crate layout](../../../docs/architecture/crates.md) and the [agent platform](../../../docs/architecture/agent-platform.md).

#![warn(unused_qualifications, rust_2018_idioms, unreachable_pub)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]
#![warn(
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason
)]

use lumen_agent_core::{
    AgentFramework, AgentId, AgentSpec, ApprovalId, ApprovalRequest, Capability, CostRecord,
    Discovery, Error, PolicyDecision, RegistryCard, Result, Run, RunId, RunStatus, SandboxProfile,
    Session, SessionId, ToolCall, ToolKind, ToolOutcome, TraceEvent, TraceKind, Usd, Workspace,
    WorkspaceId,
};
use lumen_agent_policy::PolicyEngine;

mod harness;
mod sandbox;
#[cfg(test)]
mod tests;

pub use harness::ScriptedHarness;
pub use sandbox::SandboxExecutor;

/// Trace events kept; older events are dropped in batches.
const TRACE_LIMIT: usize = 4096;
/// Cost records kept; cumulative totals stay exact after old records are dropped.
const COST_RECORD_LIMIT: usize = 4096;
/// Finished runs (and their sessions) kept; active runs are never evicted.
const RUN_HISTORY_LIMIT: usize = 1024;

/// Push keeping `vec` at most `limit` entries: at the limit, the oldest half is dropped.
fn push_bounded<T>(vec: &mut Vec<T>, item: T, limit: usize) {
    if vec.len() >= limit {
        let drop = (limit / 2).max(1);
        vec.drain(..drop);
    }
    vec.push(item);
}

#[derive(Clone, Debug)]
pub struct PendingCall {
    pub approval_id: ApprovalId,
    pub run_id: RunId,
    pub call: ToolCall,
    pub decision: PolicyDecision,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepOutcome {
    Executed(ToolOutcome),
    Waiting(ApprovalId),
    Denied,
    Completed,
    Noop,
}

#[derive(Clone, Debug)]
pub struct Platform {
    pub workspaces: Vec<Workspace>,
    pub agents: Vec<AgentSpec>,
    pub sessions: Vec<Session>,
    pub runs: Vec<Run>,
    pub approvals: Vec<ApprovalRequest>,
    pub pending: Vec<PendingCall>,
    pub traces: Vec<TraceEvent>,
    pub costs: Vec<CostRecord>,
    pub registry: Vec<RegistryCard>,
    pub policy: PolicyEngine,
    pub sandbox: SandboxExecutor,
    pub harness: ScriptedHarness,
    pub stopped: bool,
    total_cost: Usd,
    workspace_costs: Vec<(WorkspaceId, Usd)>,
    agent_costs: Vec<(AgentId, Usd)>,
    next_workspace: u64,
    next_agent: u64,
    next_session: u64,
    next_run: u64,
    next_approval: u64,
    next_trace: u64,
}

impl Platform {
    pub fn seeded() -> Self {
        let mut platform = Self {
            workspaces: Vec::new(),
            agents: Vec::new(),
            sessions: Vec::new(),
            runs: Vec::new(),
            approvals: Vec::new(),
            pending: Vec::new(),
            traces: Vec::new(),
            costs: Vec::new(),
            registry: Vec::new(),
            policy: PolicyEngine,
            sandbox: SandboxExecutor,
            harness: ScriptedHarness,
            stopped: false,
            total_cost: Usd(0),
            workspace_costs: Vec::new(),
            agent_costs: Vec::new(),
            next_workspace: 1,
            next_agent: 1,
            next_session: 1,
            next_run: 1,
            next_approval: 1,
            next_trace: 1,
        };
        platform.add_workspace("Ads Production", Usd(5_000_000));
        platform.add_workspace("Commerce Production", Usd(5_000_000));
        platform.add_workspace("Internal Tools", Usd(3_000_000));

        platform.add_agent(
            1,
            "Clamp Copywriter",
            AgentFramework::ClaudeCode,
            &["ad-copy", "review"],
            "workspaces/ads/clamp-copywriter",
            &["README.md", "campaigns/"],
            &["notes/", "out/"],
            &["docs.internal", "api.ads.internal"],
        );
        platform.add_agent(
            1,
            "Creative Codex",
            AgentFramework::Codex,
            &["ad-copy", "image-brief"],
            "workspaces/ads/creative-codex",
            &["README.md", "campaigns/"],
            &["notes/", "out/"],
            &["docs.internal", "api.ads.internal"],
        );
        platform.add_agent(
            2,
            "Checkout Ops",
            AgentFramework::Codex,
            &["commerce-ops", "refund"],
            "workspaces/commerce/checkout-ops",
            &["README.md", "src/"],
            &["notes/", "out/"],
            &["docs.internal", "api.commerce.internal"],
        );
        platform.add_agent(
            3,
            "Platform Oncall",
            AgentFramework::OpenCode,
            &["internal-tools", "oncall"],
            "workspaces/internal/platform-oncall",
            &["README.md", "src/"],
            &["notes/"],
            &["docs.internal", "api.internal"],
        );
        platform.add_agent(
            3,
            "Audit Native",
            AgentFramework::Native,
            &["audit", "policy"],
            "workspaces/internal/audit-native",
            &["README.md", "policies/"],
            &["notes/"],
            &["docs.internal"],
        );
        platform
    }

    /// Seeded platform with one real run paused at a pending write approval.
    pub fn scripted() -> Self {
        let mut platform = Self::seeded();
        let Ok(run_id) = platform.start_scripted_run(WorkspaceId(1), AgentId(1), "ad-copy") else {
            return platform;
        };
        for _ in 0..4 {
            match platform.step_run(run_id) {
                Ok(StepOutcome::Waiting(_)) => break,
                Ok(StepOutcome::Executed(_)) | Ok(StepOutcome::Denied) => {}
                Ok(StepOutcome::Completed) | Ok(StepOutcome::Noop) | Err(_) => break,
            }
        }
        platform
    }

    fn add_workspace(&mut self, name: &str, max_cost_usd: Usd) {
        let id = WorkspaceId(self.next_workspace);
        self.next_workspace = self.next_workspace.saturating_add(1);
        self.workspaces.push(Workspace {
            id,
            name: name.to_owned(),
            max_cost_usd,
        });
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "one positional argument per `AgentRun` field; a builder would only move the list"
    )]
    fn add_agent(
        &mut self,
        workspace_id: u64,
        name: &str,
        framework: AgentFramework,
        capabilities: &[&str],
        root: &str,
        fs_read: &[&str],
        fs_write: &[&str],
        net_allow: &[&str],
    ) {
        let id = AgentId(self.next_agent);
        self.next_agent = self.next_agent.saturating_add(1);
        let spec = AgentSpec {
            id,
            workspace_id: WorkspaceId(workspace_id),
            name: name.to_owned(),
            framework,
            capabilities: capabilities.iter().map(|c| Capability::from(*c)).collect(),
            sandbox: SandboxProfile {
                workspace_root: root.to_owned(),
                fs_read: fs_read.iter().map(|s| (*s).to_owned()).collect(),
                fs_write: fs_write.iter().map(|s| (*s).to_owned()).collect(),
                blocked_paths: vec![".env".into(), "secrets/".into()],
                net_allow: net_allow.iter().map(|s| (*s).to_owned()).collect(),
                timeout_ms: 30_000,
                max_cost_usd: Usd(500_000),
            },
        };
        self.registry.push(RegistryCard::from(&spec));
        self.agents.push(spec);
    }

    pub fn workspace(&self, id: WorkspaceId) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.id == id)
    }

    pub fn agent(&self, id: AgentId) -> Option<&AgentSpec> {
        self.agents.iter().find(|a| a.id == id)
    }

    pub fn run(&self, id: RunId) -> Option<&Run> {
        self.runs.iter().find(|r| r.id == id)
    }

    pub fn session(&self, id: SessionId) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn discover(&self, query: Discovery<'_>) -> Vec<&RegistryCard> {
        self.registry
            .iter()
            .filter(|card| query.matches(card))
            .collect()
    }

    pub fn workspace_cost(&self, workspace_id: WorkspaceId) -> Usd {
        self.workspace_costs
            .iter()
            .find(|(id, _)| *id == workspace_id)
            .map_or(Usd(0), |(_, cost)| *cost)
    }

    pub fn total_cost(&self) -> Usd {
        self.total_cost
    }

    pub fn agent_cost(&self, agent_id: AgentId) -> Usd {
        self.agent_costs
            .iter()
            .find(|(id, _)| *id == agent_id)
            .map_or(Usd(0), |(_, cost)| *cost)
    }

    fn evict_finished_run(&mut self) {
        while self.runs.len() >= RUN_HISTORY_LIMIT {
            let Some(index) = self.runs.iter().position(|run| !run.status.active()) else {
                return;
            };
            let removed = self.runs.remove(index);
            if !self
                .runs
                .iter()
                .any(|run| run.session_id == removed.session_id)
            {
                self.sessions
                    .retain(|session| session.id != removed.session_id);
            }
        }
    }

    pub fn start_scripted_run(
        &mut self,
        workspace_id: WorkspaceId,
        agent_id: AgentId,
        skill: &str,
    ) -> Result<RunId> {
        if self.stopped {
            return Err(Error::Stopped);
        }
        let Some(agent) = self.agent(agent_id) else {
            return Err(Error::NotFound);
        };
        if agent.workspace_id != workspace_id {
            return Err(Error::Scope);
        }
        if skill.is_empty() || !agent.capabilities.iter().any(|c| c.0 == skill) {
            return Err(Error::Scope);
        }
        if self.workspace(workspace_id).is_none() {
            return Err(Error::NotFound);
        }
        let session_id = SessionId(self.next_session);
        self.next_session = self.next_session.saturating_add(1);
        let run_id = RunId(self.next_run);
        self.next_run = self.next_run.saturating_add(1);
        self.evict_finished_run();
        self.sessions.push(Session {
            id: session_id,
            workspace_id,
            agent_id,
            skill: Capability::from(skill),
            delegated_by: None,
            memory: Vec::new(),
        });
        self.runs.push(Run {
            id: run_id,
            session_id,
            workspace_id,
            agent_id,
            status: RunStatus::Running,
            turns: 0,
        });
        self.trace(workspace_id, run_id, agent_id, 0, TraceKind::Started);
        Ok(run_id)
    }

    pub fn step_run(&mut self, run_id: RunId) -> Result<StepOutcome> {
        if self.stopped {
            return Err(Error::Stopped);
        }
        let Some(run_index) = self.runs.iter().position(|r| r.id == run_id) else {
            return Err(Error::NotFound);
        };
        let run = self.runs[run_index].clone();
        if run.status != RunStatus::Running {
            if run.status == RunStatus::AwaitingApproval {
                return Ok(StepOutcome::Noop);
            }
            return Err(Error::Inactive(run.status));
        }
        let Some(session) = self.session(run.session_id).cloned() else {
            return Err(Error::NotFound);
        };
        let Some(agent) = self.agent(run.agent_id).cloned() else {
            return Err(Error::NotFound);
        };
        let Some(call) = self.harness.call_at(run.turns, &session.skill.0) else {
            self.finish_run(run_index, RunStatus::Completed);
            return Ok(StepOutcome::Completed);
        };
        let decision = self.policy.evaluate(&agent, &call);
        match decision {
            PolicyDecision::Allow { .. } => {
                let outcome = match self.sandbox.execute(&agent, &call) {
                    Ok(outcome) => outcome,
                    Err(_) => ToolOutcome::Denied,
                };
                self.trace_run(
                    &run,
                    TraceKind::Tool {
                        tool: call.kind(),
                        decision,
                        outcome,
                    },
                );
                if matches!(outcome, ToolOutcome::Verified(_)) {
                    self.push_memory(run.session_id, call.kind());
                }
                self.charge_and_advance(run_index);
                Ok(StepOutcome::Executed(outcome))
            }
            PolicyDecision::Ask { .. } => {
                let approval_id = ApprovalId(self.next_approval);
                self.next_approval = self.next_approval.saturating_add(1);
                let kind = call.kind();
                self.approvals.push(ApprovalRequest {
                    id: approval_id,
                    workspace_id: run.workspace_id,
                    agent_id: run.agent_id,
                    run_id,
                    turn: run.turns,
                    tool: kind,
                    decision,
                    summary: format!("{} on run {} (turn {})", kind.name(), run_id, run.turns),
                });
                self.pending.push(PendingCall {
                    approval_id,
                    run_id,
                    call,
                    decision,
                });
                self.runs[run_index].status = RunStatus::AwaitingApproval;
                self.trace_run(
                    &run,
                    TraceKind::Tool {
                        tool: kind,
                        decision,
                        outcome: ToolOutcome::Pending(approval_id),
                    },
                );
                Ok(StepOutcome::Waiting(approval_id))
            }
            PolicyDecision::Deny { .. } => {
                self.trace_run(
                    &run,
                    TraceKind::Tool {
                        tool: call.kind(),
                        decision,
                        outcome: ToolOutcome::Denied,
                    },
                );
                self.charge_and_advance(run_index);
                Ok(StepOutcome::Denied)
            }
        }
    }

    /// Remove an approval and its pending call together; returns the call and its run index.
    fn take_pending(&mut self, approval_id: ApprovalId) -> Result<(PendingCall, usize)> {
        let pending_index = self
            .pending
            .iter()
            .position(|p| p.approval_id == approval_id)
            .ok_or(Error::InvalidApproval)?;
        let pending = self.pending.remove(pending_index);
        self.approvals.retain(|a| a.id != approval_id);
        let run_index = self
            .runs
            .iter()
            .position(|r| r.id == pending.run_id)
            .ok_or(Error::NotFound)?;
        Ok((pending, run_index))
    }

    /// Resolve a pending call: record `resolution` and the tool outcome, then let the run go on.
    fn resolve_pending(
        &mut self,
        pending: &PendingCall,
        run_index: usize,
        resolution: TraceKind,
        outcome: ToolOutcome,
    ) {
        let run = self.runs[run_index].clone();
        self.trace_run(&run, resolution);
        self.trace_run(
            &run,
            TraceKind::Tool {
                tool: pending.call.kind(),
                decision: pending.decision,
                outcome,
            },
        );
        if matches!(outcome, ToolOutcome::Verified(_)) {
            self.push_memory(run.session_id, pending.call.kind());
        }
        self.runs[run_index].status = RunStatus::Running;
        self.charge_and_advance(run_index);
    }

    pub fn approve(&mut self, approval_id: ApprovalId) -> Result<ToolOutcome> {
        if self.stopped {
            return Err(Error::Stopped);
        }
        let (pending, run_index) = self.take_pending(approval_id)?;
        if self.runs[run_index].status != RunStatus::AwaitingApproval {
            return Err(Error::InvalidApproval);
        }
        let agent = self
            .agent(self.runs[run_index].agent_id)
            .cloned()
            .ok_or(Error::NotFound)?;
        // A sandbox refusal at this point is a denied call, not a reason to leave the run
        // waiting on an approval that no longer exists.
        let outcome = self
            .sandbox
            .execute(&agent, &pending.call)
            .unwrap_or(ToolOutcome::Denied);
        self.resolve_pending(
            &pending,
            run_index,
            TraceKind::Approved(approval_id),
            outcome,
        );
        Ok(outcome)
    }

    pub fn reject(&mut self, approval_id: ApprovalId) -> Result<()> {
        let (pending, run_index) = self.take_pending(approval_id)?;
        self.resolve_pending(
            &pending,
            run_index,
            TraceKind::Rejected(approval_id),
            ToolOutcome::Rejected,
        );
        Ok(())
    }

    pub fn cancel_run(&mut self, run_id: RunId) -> Result<()> {
        let Some(run_index) = self.runs.iter().position(|r| r.id == run_id) else {
            return Err(Error::NotFound);
        };
        if !self.runs[run_index].status.active() {
            return Err(Error::Inactive(self.runs[run_index].status));
        }
        let run = self.runs[run_index].clone();
        self.runs[run_index].status = RunStatus::Cancelled;
        self.approvals.retain(|a| a.run_id != run_id);
        self.pending.retain(|p| p.run_id != run_id);
        self.trace_run(&run, TraceKind::Finished(RunStatus::Cancelled));
        Ok(())
    }

    pub fn emergency_stop(&mut self) {
        self.stopped = true;
        let active: Vec<usize> = self
            .runs
            .iter()
            .enumerate()
            .filter(|(_, run)| run.status.active())
            .map(|(index, _)| index)
            .collect();
        for index in active {
            let run = self.runs[index].clone();
            self.runs[index].status = RunStatus::Stopped;
            self.trace_run(&run, TraceKind::Finished(RunStatus::Stopped));
        }
        self.approvals.clear();
        self.pending.clear();
    }

    pub fn resume_after_stop(&mut self) {
        self.stopped = false;
    }

    fn push_memory(&mut self, session_id: SessionId, kind: ToolKind) {
        if let Some(session) = self.sessions.iter_mut().find(|s| s.id == session_id)
            && session.memory.len() < 32
        {
            session.memory.push(kind);
        }
    }

    fn finish_run(&mut self, run_index: usize, status: RunStatus) {
        let run = self.runs[run_index].clone();
        self.runs[run_index].status = status;
        self.trace_run(&run, TraceKind::Finished(status));
    }

    fn charge_and_advance(&mut self, run_index: usize) {
        let run = self.runs[run_index].clone();
        let Some(agent_max_cost) = self
            .agent(run.agent_id)
            .map(|agent| agent.sandbox.max_cost_usd.0)
        else {
            self.finish_run(run_index, RunStatus::Failed);
            return;
        };
        let input_tokens = 1_200_u64.saturating_add(u64::from(run.turns).saturating_mul(50));
        let output_tokens = 400_u64;
        let cost = Usd(1_800_u64.saturating_add(u64::from(run.turns).saturating_mul(200)));
        self.total_cost = Usd(self.total_cost.0.saturating_add(cost.0));
        if let Some((_, total)) = self
            .workspace_costs
            .iter_mut()
            .find(|(id, _)| *id == run.workspace_id)
        {
            *total = Usd(total.0.saturating_add(cost.0));
        } else {
            self.workspace_costs.push((run.workspace_id, cost));
        }
        if let Some((_, total)) = self
            .agent_costs
            .iter_mut()
            .find(|(id, _)| *id == run.agent_id)
        {
            *total = Usd(total.0.saturating_add(cost.0));
        } else {
            self.agent_costs.push((run.agent_id, cost));
        }
        push_bounded(
            &mut self.costs,
            CostRecord {
                workspace_id: run.workspace_id,
                agent_id: run.agent_id,
                run_id: run.id,
                turn: run.turns,
                input_tokens,
                output_tokens,
                cost_usd: cost,
            },
            COST_RECORD_LIMIT,
        );
        self.runs[run_index].turns = self.runs[run_index].turns.saturating_add(1);
        let workspace_limit = self
            .workspace(run.workspace_id)
            .map_or(agent_max_cost, |w| w.max_cost_usd.0);
        let limit = workspace_limit.min(agent_max_cost);
        if self.workspace_cost(run.workspace_id).0 > limit {
            self.finish_run(run_index, RunStatus::BudgetExceeded);
            return;
        }
        let next_turn = self.runs[run_index].turns;
        let skill = self
            .session(run.session_id)
            .map_or_else(String::new, |s| s.skill.0.clone());
        if self.harness.call_at(next_turn, &skill).is_none() {
            self.finish_run(run_index, RunStatus::Completed);
        }
    }

    fn trace_run(&mut self, run: &Run, kind: TraceKind) {
        self.trace(run.workspace_id, run.id, run.agent_id, run.turns, kind);
    }

    fn trace(
        &mut self,
        workspace_id: WorkspaceId,
        run_id: RunId,
        agent_id: AgentId,
        turn: u32,
        kind: TraceKind,
    ) {
        let sequence = self.next_trace;
        self.next_trace = self.next_trace.saturating_add(1);
        push_bounded(
            &mut self.traces,
            TraceEvent {
                sequence,
                workspace_id,
                run_id,
                agent_id,
                turn,
                kind,
            },
            TRACE_LIMIT,
        );
    }
}
