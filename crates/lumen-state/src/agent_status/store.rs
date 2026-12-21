//! Deterministic agent status store: four states per pane, strict channel precedence
//! (`hook > OSC 7501 > title/process`), the 2-minute hook-silence fallback and the done/auth
//! quiet gates. All time comes in as milliseconds, so tests drive it without a clock.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use lumen_terminal::terminal::{
    BlockedKind, ProgramState, ProgramStatusEvent, ProgramStatusReport, ReportedState,
};

use super::model::{
    AGENT_AUTH_BLOCK_QUIET_MS, AGENT_DONE_QUIET_MS, AgentOutcome, AgentStatusState, DotState,
    HOOK_SILENCE_BEFORE_PROGRAM_STATUS_FALLBACK_MS, HookUpdate, ProgramStatusFacet, StatusNotice,
    StatusOrigin, StatusPayload, StatusTransition, SubagentRow,
};
use super::title::{TitleStatus, classify_title};

/// Agent phase used to derive user-facing transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentPhase {
    NeedsYou,
    Done,
    Working,
    Rest,
}

/// One tracked terminal pane.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentStatusRow {
    pub pane_key: String,
    /// Workspace directory the pane's terminal shows, when known.
    pub workspace: Option<String>,
    pub origin: StatusOrigin,
    pub payload: StatusPayload,
    pub state_started_at: u64,
    pub received_at: u64,
    /// When the latest evidence for the current state arrived (hooks use this for the 2-minute
    /// silence fallback; title fallback uses it too).
    pub evidence_observed_at: u64,
    pub state_history: Vec<(u64, AgentStatusState)>,
    pub program_status: Option<ProgramStatusFacet>,
    pub program_working_since: Option<u64>,
    pub state_before_wait: Option<AgentStatusState>,
    pub title: Option<String>,
    pub agent_process: Option<u32>,
    /// Restored from `last-status.json` after an app restart; swept when no terminal holds it.
    #[serde(default)]
    pub stale: bool,
    /// Turn is in flight (opened by a prompt).
    #[serde(default)]
    pub turn_open: bool,
}

impl AgentStatusRow {
    fn new(
        pane_key: &str,
        origin: StatusOrigin,
        payload: StatusPayload,
        state: AgentStatusState,
        now: u64,
    ) -> Self {
        Self {
            pane_key: pane_key.to_owned(),
            workspace: None,
            origin,
            payload: StatusPayload {
                state: Some(state),
                ..payload
            },
            state_started_at: now,
            received_at: now,
            evidence_observed_at: now,
            state_history: vec![(now, state)],
            program_status: None,
            program_working_since: None,
            state_before_wait: None,
            title: None,
            agent_process: None,
            stale: false,
            turn_open: false,
        }
    }

    pub fn state(&self) -> Option<AgentStatusState> {
        self.payload.state
    }

    pub fn agent_type(&self) -> &str {
        self.payload.agent_type.as_deref().unwrap_or("agent")
    }

    pub fn phase(&self) -> AgentPhase {
        phase_of(
            self.payload.state,
            self.payload.outcome,
            self.payload.session_boundary,
        )
    }

    pub fn dot_state(&self) -> Option<DotState> {
        self.payload.dot_state()
    }

    /// True for a blocked:auth OSC state that may spike while a token refreshes.
    pub fn is_transient_auth_block(&self) -> bool {
        self.payload.state == Some(AgentStatusState::Blocked)
            && self.program_status.as_ref().is_some_and(|facet| {
                facet.state == ProgramState::Blocked && facet.kind == Some(BlockedKind::Auth)
            })
    }

    /// One-line detail a notification or sidebar card shows.
    pub fn detail(&self) -> String {
        if let Some(prompt) = self.payload.prompt.as_deref()
            && !prompt.is_empty()
        {
            return prompt.to_owned();
        }
        if let Some(facet) = &self.program_status
            && let Some(msg) = facet.msg.as_deref()
            && !msg.is_empty()
        {
            return msg.to_owned();
        }
        if let Some(tool) = self.payload.tool_name.as_deref()
            && !tool.is_empty()
        {
            return tool.to_owned();
        }
        self.title.clone().unwrap_or_default()
    }
}

fn phase_of(
    state: Option<AgentStatusState>,
    outcome: Option<AgentOutcome>,
    session_boundary: bool,
) -> AgentPhase {
    match state {
        Some(AgentStatusState::Blocked | AgentStatusState::Waiting) => AgentPhase::NeedsYou,
        Some(AgentStatusState::Working) => AgentPhase::Working,
        Some(AgentStatusState::Done) => {
            if session_boundary || outcome.is_some_and(AgentOutcome::ended_on_purpose) {
                AgentPhase::Rest
            } else {
                AgentPhase::Done
            }
        }
        None => AgentPhase::Rest,
    }
}

fn next_phase(previous: AgentPhase, observed: AgentPhase) -> AgentPhase {
    // Done only follows a turn: a fresh session or idle title rests.
    if observed == AgentPhase::Done && previous == AgentPhase::Rest {
        AgentPhase::Rest
    } else {
        observed
    }
}

fn phase_transition(from: AgentPhase, to: AgentPhase) -> Option<StatusTransition> {
    if from == to {
        return None;
    }
    match to {
        AgentPhase::NeedsYou => Some(StatusTransition::NeedsInput),
        AgentPhase::Done => Some(StatusTransition::TurnFinished),
        AgentPhase::Working => {
            if from == AgentPhase::NeedsYou {
                None
            } else {
                Some(StatusTransition::PromptSubmitted)
            }
        }
        AgentPhase::Rest => None,
    }
}

fn transition_outcome(
    outcome: Option<AgentOutcome>,
    session_boundary: bool,
) -> Option<StatusTransition> {
    let _ = session_boundary;
    match outcome {
        Some(AgentOutcome::Failure | AgentOutcome::Interruption) => Some(StatusTransition::Errored),
        _ => None,
    }
}

#[derive(Clone, Debug)]
struct PendingNotice {
    due_at: u64,
    state_started_at: u64,
    notice: StatusNotice,
}

/// Program status record set for a pane (root + child records).
#[derive(Clone, Debug, Default)]
struct ProgramRecords {
    root: Option<ProgramStatusReport>,
    children: HashMap<String, ProgramStatusReport>,
}

/// Multi-pane status store.
#[derive(Debug, Default)]
pub struct AgentStatusStore {
    rows: HashMap<String, AgentStatusRow>,
    records: HashMap<String, ProgramRecords>,
    pending_done: HashMap<String, PendingNotice>,
    pending_auth: HashMap<String, PendingNotice>,
    notices: Vec<StatusNotice>,
    removed: Vec<String>,
}

impl AgentStatusStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn rows(&self) -> impl Iterator<Item = &AgentStatusRow> {
        self.rows.values()
    }

    pub fn row(&self, pane_key: &str) -> Option<&AgentStatusRow> {
        self.rows.get(pane_key)
    }

    pub fn row_mut(&mut self, pane_key: &str) -> Option<&mut AgentStatusRow> {
        self.rows.get_mut(pane_key)
    }

    pub fn upsert_restored(&mut self, mut row: AgentStatusRow) {
        row.stale = true;
        self.rows.insert(row.pane_key.clone(), row);
    }

    pub fn set_workspace(&mut self, pane_key: &str, workspace: &str) {
        if let Some(row) = self.rows.get_mut(pane_key) {
            row.workspace = Some(workspace.to_owned());
        }
    }

    /// Rows for a workspace, newest activity first.
    pub fn rows_for_workspace(&self, workspace: &str) -> Vec<&AgentStatusRow> {
        let mut rows: Vec<&AgentStatusRow> = self
            .rows
            .values()
            .filter(|row| row.workspace.as_deref() == Some(workspace))
            .collect();
        rows.sort_by_key(|row| std::cmp::Reverse(row.received_at));
        rows
    }

    /// Take notices ready to announce.
    pub fn drain_notices(&mut self) -> Vec<StatusNotice> {
        std::mem::take(&mut self.notices)
    }

    /// Panes whose rows were removed since the last call (terminal closed or agent exited).
    pub fn drain_removed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.removed)
    }

    fn push_notice(
        &mut self,
        row: &AgentStatusRow,
        transition: StatusTransition,
        outcome: Option<AgentOutcome>,
    ) {
        let notice = StatusNotice {
            pane_key: row.pane_key.clone(),
            agent_type: row.agent_type().to_owned(),
            transition,
            title: row.payload.prompt.clone().or_else(|| row.title.clone()),
            detail: Some(row.detail()),
            outcome,
        };
        match transition {
            StatusTransition::TurnFinished | StatusTransition::Errored => {
                self.pending_done.insert(
                    row.pane_key.clone(),
                    PendingNotice {
                        due_at: row.received_at.saturating_add(AGENT_DONE_QUIET_MS),
                        state_started_at: row.state_started_at,
                        notice,
                    },
                );
            }
            StatusTransition::NeedsInput => {
                if row.is_transient_auth_block() {
                    self.pending_auth.insert(
                        row.pane_key.clone(),
                        PendingNotice {
                            due_at: row.received_at.saturating_add(AGENT_AUTH_BLOCK_QUIET_MS),
                            state_started_at: row.state_started_at,
                            notice,
                        },
                    );
                } else {
                    self.pending_auth.remove(&row.pane_key);
                    self.notices.push(notice);
                }
            }
            StatusTransition::PromptSubmitted => {}
        }
    }

    fn take_auth_escalation(
        &mut self,
        pane_key: &str,
        new_state: Option<AgentStatusState>,
    ) -> Option<PendingNotice> {
        if !new_state.is_some_and(AgentStatusState::needs_you) {
            return None;
        }
        let pending = self.pending_auth.remove(pane_key)?;
        let still_transient = self
            .rows
            .get(pane_key)
            .is_some_and(AgentStatusRow::is_transient_auth_block);
        if still_transient {
            self.pending_auth.insert(pane_key.to_owned(), pending);
            None
        } else {
            Some(pending)
        }
    }

    fn cancel_gates_for(
        &mut self,
        pane_key: &str,
        new_state: Option<AgentStatusState>,
        state_started_at: u64,
    ) {
        if new_state != Some(AgentStatusState::Done) {
            self.pending_done.remove(pane_key);
        }
        if self
            .pending_done
            .get(pane_key)
            .is_some_and(|pending| pending.state_started_at != state_started_at)
        {
            self.pending_done.remove(pane_key);
        }
        if new_state != Some(AgentStatusState::Blocked) {
            // A non-auth escalation publishes new work immediately; the auth gate only holds a
            // bare blocked:auth spike.
            self.pending_auth.remove(pane_key);
        }
    }

    /// Apply one normalised hook update. Returns the row state after the update.
    #[allow(
        clippy::too_many_lines,
        reason = "the hook transition rules read as one ordered table; extracting helpers hides which field wins"
    )]
    pub fn apply_hook(&mut self, update: HookUpdate, now: u64) -> Option<AgentStatusState> {
        let pane_key = update.pane_key.clone();
        if pane_key.is_empty() {
            return None;
        }
        let previous_phase = self
            .rows
            .get(&pane_key)
            .map_or(AgentPhase::Rest, AgentStatusRow::phase);
        let previous_state = self.rows.get(&pane_key).and_then(AgentStatusRow::state);

        // Plugin/tool hooks after Stop never reopen a finished turn.
        let is_tool_event = matches!(
            update.event_name.as_str(),
            "PreToolUse" | "PostToolUse" | "PostToolUseFailure" | "PostToolBatch"
        );
        if is_tool_event
            && !update.opens_turn
            && previous_state == Some(AgentStatusState::Done)
            && self
                .rows
                .get(&pane_key)
                .is_some_and(|row| row.origin == StatusOrigin::Hook)
        {
            return previous_state;
        }

        // ElicitationResult restores the state the elicitation displaced.
        if update.event_name == "ElicitationResult" {
            let row = self.rows.get_mut(&pane_key)?;
            if row.payload.state != Some(AgentStatusState::Waiting) {
                return row.payload.state;
            }
            let restored = row
                .state_before_wait
                .take()
                .unwrap_or(AgentStatusState::Working);
            row.payload.state = Some(restored);
            row.payload.session_boundary = false;
            row.payload.outcome = None;
            row.state_started_at = now;
            row.received_at = now;
            row.evidence_observed_at = now;
            row.state_history.push((now, restored));
            return Some(restored);
        }

        // Roster-only events (subagent start/stop) merge children into the lead row.
        if update.payload.state.is_none() && !update.payload.subagents.is_empty() {
            self.merge_subagents(&pane_key, update, now);
            return self.rows.get(&pane_key).and_then(AgentStatusRow::state);
        }
        let new_state = update.payload.state?;

        let row = match self.rows.get_mut(&pane_key) {
            Some(row) => row,
            None => {
                let mut row = AgentStatusRow::new(
                    &pane_key,
                    StatusOrigin::Hook,
                    update.payload.clone(),
                    new_state,
                    now,
                );
                row.workspace = update.payload.workspace.clone();
                self.rows.insert(pane_key.clone(), row);
                let row = self.rows.get_mut(&pane_key)?;
                row.turn_open = update.opens_turn;
                let phase = row.phase();
                let observed = next_phase(AgentPhase::Rest, phase);
                let transition = phase_transition(AgentPhase::Rest, observed).and_then(|t| {
                    if new_state == AgentStatusState::Done {
                        transition_outcome(row.payload.outcome, row.payload.session_boundary)
                            .or(Some(t))
                    } else {
                        Some(t)
                    }
                });
                if let Some(transition) = transition {
                    let outcome = row.payload.outcome;
                    let row = self.rows.get(&pane_key).cloned()?;
                    self.push_notice(&row, transition, outcome);
                }
                return Some(new_state);
            }
        };

        // Persist identity and prompt across sparse events.
        let previous_prompt = row.payload.prompt.clone();
        let previous_session = row.payload.provider_session.clone();
        let previous_transcript = row.payload.transcript_path.clone();
        let previous_model = row.payload.model.clone();
        let previous_tool = row.payload.tool_name.clone();
        let previous_agent_type = row.payload.agent_type.clone();
        let previous_facet = row.program_status.clone();
        let previous_working_since = row.program_working_since;
        let previous_history = row.state_history.clone();
        let previous_workspace = row.workspace.clone();

        let same_state = row.payload.state == Some(new_state);
        let entering_wait = new_state == AgentStatusState::Waiting
            && !matches!(
                row.payload.state,
                Some(AgentStatusState::Waiting | AgentStatusState::Blocked)
            );
        let mut payload = update.payload;
        if payload.prompt.is_none() {
            payload.prompt = previous_prompt;
        }
        if payload.provider_session.is_none() {
            payload.provider_session = previous_session;
        }
        if payload.transcript_path.is_none() {
            payload.transcript_path = previous_transcript;
        }
        if payload.model.is_none() {
            payload.model = previous_model;
        }
        if payload.agent_type.is_none() {
            payload.agent_type = previous_agent_type;
        }
        if payload.workspace.is_none() {
            payload.workspace = previous_workspace.clone();
        }
        let is_post_tool = matches!(
            update.event_name.as_str(),
            "PostToolUse" | "PostToolUseFailure" | "PostToolBatch" | "AfterTool"
        );
        if is_post_tool {
            payload.tool_name = None;
            payload.tool_input = None;
        } else if payload.tool_name.is_none() {
            payload.tool_name = previous_tool;
        }
        if update.event_name == "UserPromptSubmit" {
            payload.tool_name = None;
            payload.tool_input = None;
        }
        // A tool hook that arrives after a turn ended must not reopen it (plugin calls).
        let plugin_after_stop = is_post_tool
            && !update.opens_turn
            && row.payload.state == Some(AgentStatusState::Done)
            && row.origin == StatusOrigin::Hook;
        if plugin_after_stop {
            payload.state = row.payload.state;
        }

        row.origin = StatusOrigin::Hook;
        row.stale = false;
        if payload.workspace.is_some() {
            row.workspace = payload.workspace.clone();
        }
        row.payload = payload;
        row.payload.state = Some(new_state);
        row.program_status = previous_facet;
        row.program_working_since = previous_working_since;
        row.state_history = previous_history;
        row.received_at = now;
        row.evidence_observed_at = now;
        if entering_wait {
            row.state_before_wait = row.state_history.last().map(|(_, state)| *state);
        }
        if !same_state {
            row.state_started_at = now;
            row.state_history.push((now, new_state));
        }
        if update.turn_boundary {
            row.turn_open = false;
        }
        if update.opens_turn {
            row.turn_open = true;
        }
        if new_state == AgentStatusState::Done
            && row.payload.session_boundary
            && update.event_name == "SessionStart"
        {
            row.turn_open = false;
        }
        let new_phase = row.phase();
        let observed = next_phase(previous_phase, new_phase);
        let mut transition = phase_transition(previous_phase, observed);
        if new_phase == AgentPhase::Done
            && let Some(outcome_transition) =
                transition_outcome(row.payload.outcome, row.payload.session_boundary)
            && transition == Some(StatusTransition::TurnFinished)
        {
            transition = Some(outcome_transition);
        }
        let outcome = row.payload.outcome;
        let pane = pane_key.clone();
        let state_started_at = row.state_started_at;
        let row_snapshot = row.clone();
        self.cancel_gates_for(&pane, Some(new_state), state_started_at);
        if same_state && transition.is_none() {
            return Some(new_state);
        }
        if let Some(transition) = transition {
            self.push_notice(&row_snapshot, transition, outcome);
        }
        Some(new_state)
    }

    fn merge_subagents(&mut self, pane_key: &str, update: HookUpdate, now: u64) {
        let Some(row) = self.rows.get_mut(pane_key) else {
            let mut payload = update.payload.clone();
            payload.state = Some(AgentStatusState::Working);
            payload.session_boundary = false;
            let mut row = AgentStatusRow::new(
                pane_key,
                StatusOrigin::Hook,
                payload,
                AgentStatusState::Working,
                now,
            );
            row.subagents_merge(&update.payload.subagents);
            self.rows.insert(pane_key.to_owned(), row);
            return;
        };
        row.received_at = now;
        row.evidence_observed_at = now;
        row.subagents_merge(&update.payload.subagents);
    }

    /// Apply one OSC 7501 event from a pane's terminal stream.
    pub fn apply_program_status(&mut self, pane_key: &str, event: ProgramStatusEvent, now: u64) {
        if pane_key.is_empty() {
            return;
        }
        match event {
            ProgramStatusEvent::Query => {}
            ProgramStatusEvent::PromptStart | ProgramStatusEvent::FullReset => {
                let had_records = self.records.remove(pane_key).is_some();
                let is_osc_row = self
                    .rows
                    .get(pane_key)
                    .is_some_and(|row| row.origin == StatusOrigin::Osc);
                if let Some(row) = self.rows.get_mut(pane_key) {
                    row.program_status = None;
                    row.program_working_since = None;
                }
                if had_records && is_osc_row {
                    self.rows.remove(pane_key);
                    self.removed.push(pane_key.to_owned());
                    self.pending_done.remove(pane_key);
                    self.pending_auth.remove(pane_key);
                }
            }
            ProgramStatusEvent::Report(report) => self.apply_program_report(pane_key, report, now),
        }
    }

    #[allow(
        clippy::too_many_lines,
        reason = "the OSC projection and hook-precedence rules read as one ordered block"
    )]
    fn apply_program_report(&mut self, pane_key: &str, report: ProgramStatusReport, now: u64) {
        if let Some(id) = report.id.as_deref() {
            let child_state = match report.state {
                ReportedState::State(ProgramState::Working) => Some(AgentStatusState::Working),
                ReportedState::State(ProgramState::Blocked) => Some(match report.kind {
                    Some(kind) if kind.is_turn_scoped() => AgentStatusState::Waiting,
                    _ => AgentStatusState::Blocked,
                }),
                ReportedState::State(ProgramState::Idle) => Some(AgentStatusState::Done),
                ReportedState::Clear => None,
                _ => None,
            };
            let finish = matches!(
                report.state,
                ReportedState::State(ProgramState::Idle | ProgramState::Done | ProgramState::Error)
                    | ReportedState::Clear
            );
            self.records
                .entry(pane_key.to_owned())
                .or_default()
                .children
                .insert(id.to_owned(), report.clone());
            if let Some(row) = self.rows.get_mut(pane_key)
                && let Some(state) = child_state
            {
                if finish {
                    row.payload.subagents.retain(|child| child.id != id);
                } else if let Some(child) = row
                    .payload
                    .subagents
                    .iter_mut()
                    .find(|child| child.id == id)
                {
                    child.state = state;
                    child.tool_name = report.title.clone();
                    child.updated_at = now;
                } else {
                    row.payload.subagents.push(SubagentRow {
                        id: id.to_owned(),
                        agent_type: report
                            .app
                            .clone()
                            .map(|app| app_agent_type(&app).to_owned()),
                        state,
                        tool_name: report.title.clone(),
                        updated_at: now,
                    });
                }
            }
            return;
        }
        let records = self.records.entry(pane_key.to_owned()).or_default();
        let previous_root = records.root.clone();
        if report.state == ReportedState::Clear {
            records.root = None;
            if records.children.is_empty() {
                if let Some(row) = self.rows.get_mut(pane_key) {
                    row.program_status = None;
                    row.program_working_since = None;
                }
                if self
                    .rows
                    .get(pane_key)
                    .is_some_and(|row| row.origin == StatusOrigin::Osc)
                {
                    self.rows.remove(pane_key);
                    self.removed.push(pane_key.to_owned());
                }
            }
            return;
        }
        records.root = Some(report.clone());
        let previous_working = previous_root
            .as_ref()
            .is_some_and(|root| root.state == ReportedState::State(ProgramState::Working));
        let now_working = report.state == ReportedState::State(ProgramState::Working);
        let facet = ProgramStatusFacet {
            state: match report.state {
                ReportedState::State(state) => state,
                ReportedState::Clear => ProgramState::Idle,
            },
            kind: report.kind,
            progress: report.progress,
            title: report.title.clone(),
            msg: report.msg.clone(),
            app: report.app.clone(),
            updated_at: now,
        };
        let Some(projected) = project_root(&report, previous_root.as_ref()) else {
            return;
        };
        if let Some(existing) = self.rows.get_mut(pane_key) {
            existing.program_status = Some(facet.clone());
            if now_working && !previous_working {
                existing.program_working_since = Some(now);
            } else if !now_working {
                existing.program_working_since = None;
            }
        }
        let (projected_state, session_boundary, outcome) = projected;
        let previous_phase = self
            .rows
            .get(pane_key)
            .map_or(AgentPhase::Rest, AgentStatusRow::phase);
        let yield_allowed = match self.rows.get(pane_key) {
            None => true,
            Some(row) => {
                if row.origin != StatusOrigin::Hook {
                    true
                } else {
                    let program_working_since = row.program_working_since;
                    hook_yield_ends_at(row, projected_state, program_working_since, now)
                }
            }
        };
        if !yield_allowed {
            return;
        }
        let existing = self.rows.get_mut(pane_key);
        if let Some(row) = existing {
            let same_state = row.payload.state == Some(projected_state);
            let previous_prompt = row.payload.prompt.clone();
            let previous_session = row.payload.provider_session.clone();
            let previous_model = row.payload.model.clone();
            let previous_agent_type = row.payload.agent_type.clone();
            let previous_facet = row.program_status.clone();
            let previous_working_since = row.program_working_since;
            let previous_history = row.state_history.clone();
            let was_app = row
                .program_status
                .as_ref()
                .and_then(|facet| facet.app.clone());
            row.origin = StatusOrigin::Osc;
            row.stale = false;
            row.payload = StatusPayload {
                state: Some(projected_state),
                agent_type: previous_agent_type.or_else(|| {
                    report
                        .app
                        .as_deref()
                        .map(|app| app_agent_type(app).to_owned())
                }),
                prompt: previous_prompt,
                provider_session: previous_session,
                model: previous_model,
                session_boundary,
                outcome,
                ..StatusPayload::default()
            };
            if let Some(app) = report.app.as_deref() {
                row.payload.agent_type = Some(app_agent_type(app).to_owned());
            } else if row.payload.agent_type.is_none() {
                row.payload.agent_type = was_app;
            }
            row.program_status = previous_facet.or(Some(facet));
            row.program_working_since = previous_working_since;
            row.state_history = previous_history;
            if row.payload.agent_type.is_none() {
                row.payload.agent_type = Some("agent".to_owned());
            }
            row.received_at = now;
            row.evidence_observed_at = now;
            if !same_state {
                row.state_started_at = now;
                row.state_history.push((now, projected_state));
            }
            let new_phase = row.phase();
            let observed = next_phase(previous_phase, new_phase);
            let mut transition = phase_transition(previous_phase, observed);
            if new_phase == AgentPhase::Done
                && let Some(outcome_transition) = transition_outcome(outcome, session_boundary)
                && transition == Some(StatusTransition::TurnFinished)
            {
                transition = Some(outcome_transition);
            }
            let state_started_at = row.state_started_at;
            let row_snapshot = row.clone();
            let escalated = self.take_auth_escalation(pane_key, Some(projected_state));
            self.cancel_gates_for(pane_key, Some(projected_state), state_started_at);
            if let Some(transition) = transition {
                self.push_notice(&row_snapshot, transition, outcome);
            } else if let Some(pending) = escalated {
                self.notices.push(pending.notice);
            }
            return;
        }
        // No row yet: an OSC report creates one.
        let mut payload = StatusPayload {
            state: Some(projected_state),
            agent_type: Some(
                report
                    .app
                    .as_deref()
                    .map_or("agent", app_agent_type)
                    .to_owned(),
            ),
            session_boundary,
            outcome,
            ..StatusPayload::default()
        };
        if payload.session_boundary {
            payload.outcome = outcome;
        }
        let mut row =
            AgentStatusRow::new(pane_key, StatusOrigin::Osc, payload, projected_state, now);
        row.program_status = Some(facet);
        if now_working {
            row.program_working_since = Some(now);
        }
        let observed = row.phase();
        let effective = next_phase(AgentPhase::Rest, observed);
        let transition = phase_transition(AgentPhase::Rest, effective);
        let row_snapshot = row.clone();
        self.rows.insert(pane_key.to_owned(), row);
        if let Some(transition) = transition {
            self.push_notice(&row_snapshot, transition, outcome);
        }
    }

    /// Apply a terminal title. Title evidence is the legacy fallback: it only decides a pane no
    /// hook or OSC report owns, or one whose owner has been silent for two minutes and the
    /// title shows activity the row has left.
    pub fn apply_title(
        &mut self,
        pane_key: &str,
        title: &str,
        workspace: Option<&str>,
        now: u64,
    ) -> bool {
        let Some(status) = classify_title(title) else {
            // A shell title while a title-owned row is at rest proves the agent exited.
            if let Some(row) = self.rows.get(pane_key)
                && row.origin == StatusOrigin::Title
                && row.payload.state != Some(AgentStatusState::Working)
            {
                self.rows.remove(pane_key);
                self.removed.push(pane_key.to_owned());
                return true;
            }
            if let Some(row) = self.rows.get_mut(pane_key)
                && row.origin == StatusOrigin::Title
            {
                row.title = Some(title.to_owned());
            }
            return false;
        };
        let new_state = status.state();
        let silent = self.rows.get(pane_key).is_none_or(|row| {
            now.saturating_sub(row.evidence_observed_at)
                >= HOOK_SILENCE_BEFORE_PROGRAM_STATUS_FALLBACK_MS
        });
        if let Some(row) = self.rows.get_mut(pane_key) {
            let owned = row.origin == StatusOrigin::Hook || row.origin == StatusOrigin::Osc;
            if owned
                && !(silent && row.payload.state != Some(new_state) && status != TitleStatus::Idle)
            {
                if row.title.as_deref() != Some(title) {
                    row.title = Some(title.to_owned());
                }
                return false;
            }
            if row.title.as_deref() == Some(title)
                && row.payload.state == Some(new_state)
                && row.origin == StatusOrigin::Title
            {
                return false;
            }
        }
        let previous_phase = self
            .rows
            .get(pane_key)
            .map_or(AgentPhase::Rest, AgentStatusRow::phase);
        let session_boundary = false;
        let row = match self.rows.get_mut(pane_key) {
            Some(row) => {
                let same =
                    row.payload.state == Some(new_state) && row.origin == StatusOrigin::Title;
                row.origin = StatusOrigin::Title;
                row.stale = false;
                row.title = Some(title.to_owned());
                if workspace.is_some() {
                    row.workspace = workspace.map(str::to_owned);
                }
                row.payload.state = Some(new_state);
                row.payload.session_boundary = session_boundary;
                row.payload.outcome = None;
                row.received_at = now;
                row.evidence_observed_at = now;
                if !same {
                    row.state_started_at = now;
                    row.state_history.push((now, new_state));
                }
                if same {
                    return false;
                }
                row.clone()
            }
            None => {
                let payload = StatusPayload {
                    state: Some(new_state),
                    agent_type: Some("agent".to_owned()),
                    session_boundary,
                    ..StatusPayload::default()
                };
                let mut row =
                    AgentStatusRow::new(pane_key, StatusOrigin::Title, payload, new_state, now);
                row.title = Some(title.to_owned());
                row.workspace = workspace.map(str::to_owned);
                self.rows.insert(pane_key.to_owned(), row.clone());
                row
            }
        };
        let new_phase = row.phase();
        let observed = next_phase(previous_phase, new_phase);
        if let Some(transition) = phase_transition(previous_phase, observed) {
            let outcome = row.payload.outcome;
            self.cancel_gates_for(pane_key, Some(new_state), row.state_started_at);
            self.push_notice(&row, transition, outcome);
        }
        true
    }

    /// Set the pane's workspace path (terminal cwd report or launch directory).
    pub fn set_pane_workspace(&mut self, pane_key: &str, workspace: &str) -> bool {
        let Some(row) = self.rows.get_mut(pane_key) else {
            return false;
        };
        if row.workspace.as_deref() == Some(workspace) {
            return false;
        }
        row.workspace = Some(workspace.to_owned());
        true
    }

    /// Foreground process fallback: record a recognized agent process; a missing process clears
    /// a process/title-owned row after its terminal closed.
    pub fn apply_process(
        &mut self,
        pane_key: &str,
        process: Option<(&str, u32)>,
        workspace: Option<&str>,
        now: u64,
    ) -> bool {
        match process {
            Some((agent, pid)) => {
                if let Some(row) = self.rows.get_mut(pane_key) {
                    let changed = row.agent_process != Some(pid) || row.stale;
                    row.agent_process = Some(pid);
                    row.stale = false;
                    if workspace.is_some() {
                        row.workspace = workspace.map(str::to_owned);
                    }
                    return changed;
                }
                let payload = StatusPayload {
                    state: Some(AgentStatusState::Working),
                    agent_type: Some(agent.to_owned()),
                    ..StatusPayload::default()
                };
                let mut row = AgentStatusRow::new(
                    pane_key,
                    StatusOrigin::Process,
                    payload,
                    AgentStatusState::Working,
                    now,
                );
                row.agent_process = Some(pid);
                row.workspace = workspace.map(str::to_owned);
                self.rows.insert(pane_key.to_owned(), row);
                true
            }
            None => {
                let Some(row) = self.rows.get(pane_key) else {
                    return false;
                };
                if row.origin == StatusOrigin::Process
                    || (row.origin == StatusOrigin::Title
                        && row.payload.state != Some(AgentStatusState::Working))
                {
                    self.rows.remove(pane_key);
                    self.removed.push(pane_key.to_owned());
                    self.records.remove(pane_key);
                    self.pending_done.remove(pane_key);
                    self.pending_auth.remove(pane_key);
                    return true;
                }
                false
            }
        }
    }

    /// A terminal pane closed or its shell exited: drop its row and records.
    pub fn clear_pane(&mut self, pane_key: &str) -> bool {
        self.records.remove(pane_key);
        self.pending_done.remove(pane_key);
        self.pending_auth.remove(pane_key);
        let removed = self.rows.remove(pane_key).is_some();
        if removed {
            self.removed.push(pane_key.to_owned());
        }
        removed
    }

    /// Drop restored rows whose pane no longer exists in the live app.
    pub fn sweep_stale(&mut self, live_panes: &[String]) -> usize {
        let stale: Vec<String> = self
            .rows
            .iter()
            .filter(|(key, row)| row.stale && !live_panes.iter().any(|live| live == *key))
            .map(|(key, _)| key.clone())
            .collect();
        for key in &stale {
            self.rows.remove(key);
            self.removed.push(key.clone());
        }
        stale.len()
    }

    /// Advance the quiet gates to `now` and publish any notice whose delay elapsed.
    pub fn tick(&mut self, now: u64) {
        let due_done: Vec<String> = self
            .pending_done
            .iter()
            .filter(|(_, pending)| now >= pending.due_at)
            .map(|(key, _)| key.clone())
            .collect();
        for key in due_done {
            let Some(pending) = self.pending_done.remove(&key) else {
                continue;
            };
            let current_ok = self.rows.get(&key).is_some_and(|row| {
                row.payload.state == Some(AgentStatusState::Done)
                    && row.state_started_at == pending.state_started_at
                    && !row
                        .payload
                        .outcome
                        .is_some_and(AgentOutcome::ended_on_purpose)
            });
            if current_ok {
                self.notices.push(pending.notice);
            }
        }
        let due_auth: Vec<String> = self
            .pending_auth
            .iter()
            .filter(|(_, pending)| now >= pending.due_at)
            .map(|(key, _)| key.clone())
            .collect();
        for key in due_auth {
            let Some(pending) = self.pending_auth.remove(&key) else {
                continue;
            };
            let current = self.rows.get(&key);
            let still_auth = current.is_some_and(|row| {
                row.is_transient_auth_block() && row.state_started_at == pending.state_started_at
            });
            if still_auth
                || current.is_some_and(|row| row.payload.state == Some(AgentStatusState::Waiting))
            {
                self.notices.push(pending.notice);
            }
        }
    }

    /// Rolled-up dot for a workspace across every external agent row in it.
    pub fn workspace_dot(&self, workspace: &str) -> Option<DotState> {
        let mut best: Option<(u8, DotState)> = None;
        for row in self.rows_for_workspace(workspace) {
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

    /// Serialisable snapshot for `last-status.json`.
    pub fn save_to(&self, path: &std::path::Path) -> Result<(), String> {
        #[derive(Serialize)]
        struct Saved<'a> {
            version: u32,
            rows: Vec<&'a AgentStatusRow>,
        }
        let mut rows: Vec<&AgentStatusRow> = self.rows.values().collect();
        rows.sort_by_key(|row| row.pane_key.clone());
        rows.truncate(64);
        let text =
            serde_json::to_string(&Saved { version: 1, rows }).map_err(|err| err.to_string())?;
        if text.len() > 128 * 1024 {
            return Err("agent status snapshot exceeds 128 KiB".to_owned());
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
            set_owner_only_dir(parent);
        }
        lumen_core::fsutil::write_atomic(path, text).map_err(|err| err.to_string())?;
        set_owner_only_file(path);
        Ok(())
    }

    /// Load `last-status.json`; every restored row starts stale and is swept when its pane is gone.
    pub fn load_from(path: &std::path::Path) -> Vec<AgentStatusRow> {
        #[derive(Deserialize)]
        struct Saved {
            #[serde(default)]
            version: u32,
            #[serde(default)]
            rows: Vec<AgentStatusRow>,
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            return Vec::new();
        };
        if text.len() > 128 * 1024 {
            return Vec::new();
        }
        let Ok(mut saved) = serde_json::from_str::<Saved>(&text) else {
            return Vec::new();
        };
        if saved.version != 1 {
            return Vec::new();
        }
        for row in &mut saved.rows {
            row.stale = true;
        }
        saved.rows.truncate(64);
        saved.rows
    }
}

impl AgentStatusRow {
    fn subagents_merge(&mut self, children: &[SubagentRow]) {
        for child in children {
            if let Some(existing) = self
                .payload
                .subagents
                .iter_mut()
                .find(|row| row.id == child.id)
            {
                existing.state = child.state;
                existing.tool_name = child.tool_name.clone();
                existing.agent_type = child.agent_type.clone().or(existing.agent_type.take());
                existing.updated_at = child.updated_at;
            } else {
                self.payload.subagents.push(child.clone());
            }
        }
    }
}

/// `app` ids whose Lumen agent id differs.
pub fn app_agent_type(app: &str) -> &str {
    match app {
        "claude-code" => "claude",
        "dsh-tui" => "dsh",
        "grok-build" => "grok",
        "kimi-code" => "kimi",
        "kiro-cli" => "kiro",
        "mcode" => "minimax-code",
        "qodercli" => "qoder",
        "qoderclicn" => "qoder-cn",
        other => other,
    }
}

/// Project an OSC 7501 root report onto the row payload.
fn project_root(
    report: &ProgramStatusReport,
    previous: Option<&ProgramStatusReport>,
) -> Option<(AgentStatusState, bool, Option<AgentOutcome>)> {
    let previous_state = previous.map(|root| root.state);
    match report.state {
        ReportedState::State(ProgramState::Working) => {
            Some((AgentStatusState::Working, false, None))
        }
        ReportedState::State(ProgramState::Blocked) => {
            let state = match report.kind {
                Some(kind) if kind.is_turn_scoped() => AgentStatusState::Waiting,
                _ => AgentStatusState::Blocked,
            };
            Some((state, false, None))
        }
        ReportedState::State(ProgramState::Done) => {
            Some((AgentStatusState::Done, false, Some(AgentOutcome::Success)))
        }
        ReportedState::State(ProgramState::Error) => {
            Some((AgentStatusState::Done, false, Some(AgentOutcome::Failure)))
        }
        ReportedState::State(ProgramState::Idle) => {
            if previous_state == Some(ReportedState::State(ProgramState::Done)) {
                return None;
            }
            if report.app.as_deref() == Some("opencode") {
                Some((AgentStatusState::Done, false, None))
            } else {
                Some((AgentStatusState::Done, true, None))
            }
        }
        ReportedState::Clear => None,
    }
}

/// When an OSC 7501 state may take over a hook-owned row: the hook must be silent for two
/// minutes on a state the program has left, and a settled turn only yields to work begun after it.
fn hook_yield_ends_at(
    row: &AgentStatusRow,
    projected_state: AgentStatusState,
    program_working_since: Option<u64>,
    now: u64,
) -> bool {
    if row.origin != StatusOrigin::Hook {
        return true;
    }
    let Some(previous_state) = row.payload.state else {
        return true;
    };
    if previous_state == projected_state {
        return false;
    }
    let silence_end = row
        .received_at
        .saturating_add(HOOK_SILENCE_BEFORE_PROGRAM_STATUS_FALLBACK_MS);
    if previous_state == AgentStatusState::Done {
        if matches!(
            projected_state,
            AgentStatusState::Waiting | AgentStatusState::Working
        ) {
            let done_at = row.evidence_observed_at;
            match program_working_since {
                Some(since) if since > done_at => {
                    if projected_state == AgentStatusState::Waiting {
                        return true;
                    }
                    return now >= silence_end;
                }
                _ => return false,
            }
        }
        return false;
    }
    if matches!(
        previous_state,
        AgentStatusState::Waiting | AgentStatusState::Blocked
    ) && projected_state == AgentStatusState::Working
        && program_working_since.is_some_and(|since| since <= row.received_at)
    {
        return false;
    }
    now >= silence_end
}

fn set_owner_only_file(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn set_owner_only_dir(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = path;
}
