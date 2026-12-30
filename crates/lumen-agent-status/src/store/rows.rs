//! One pane's status row and the phases it moves through.

use super::*;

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
    pub(super) fn new(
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

impl AgentStatusRow {
    pub(super) fn subagents_merge(&mut self, children: &[SubagentRow]) {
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
