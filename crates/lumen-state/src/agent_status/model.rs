//! The agent status model shared by the three tracking channels: managed hooks, OSC 7501 and
//! the terminal title / foreground-process fallback.

use serde::{Deserialize, Serialize};

use lumen_terminal::terminal::{BlockedKind, ProgramState};

/// Lifecycle state of an external agent in a terminal pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatusState {
    Working,
    Blocked,
    Waiting,
    Done,
}

impl AgentStatusState {
    pub const ALL: [Self; 4] = [Self::Working, Self::Blocked, Self::Waiting, Self::Done];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Blocked => "blocked",
            Self::Waiting => "waiting",
            Self::Done => "done",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == value)
    }

    /// Whether this state waits on the person (an approval, a question, a sign-in).
    pub const fn needs_you(self) -> bool {
        matches!(self, Self::Blocked | Self::Waiting)
    }
}

/// Which channel currently owns a row's state. Hooks win; OSC 7501 fills in where hooks do not
/// speak; the title and process fallbacks cover panes without either.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusOrigin {
    #[default]
    Hook,
    Osc,
    Title,
    Process,
}

/// How a turn settled. Absent means unknown (never success).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentOutcome {
    Success,
    Failure,
    Cancellation,
    Superseded,
    Interruption,
    Unconfirmed,
}

impl AgentOutcome {
    /// Faults outrank combined state as news; cancellation/supersession marks wait for done.
    pub const fn ends_uncleanly(self) -> bool {
        !matches!(self, Self::Success)
    }

    /// Intentional Stop/replacement is not news.
    pub const fn ended_on_purpose(self) -> bool {
        matches!(self, Self::Cancellation | Self::Superseded)
    }
}

/// One child agent in the roster of a pane.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentRow {
    pub id: String,
    pub agent_type: Option<String>,
    pub state: AgentStatusState,
    pub tool_name: Option<String>,
    pub updated_at: u64,
}

/// The OSC 7501 report attached to a row as a facet: it rides along with whichever producer owns
/// the state and never decides it once a hook owns the row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramStatusFacet {
    pub state: ProgramState,
    pub kind: Option<BlockedKind>,
    pub progress: Option<u8>,
    pub title: Option<String>,
    pub msg: Option<String>,
    pub app: Option<String>,
    pub updated_at: u64,
}

/// Normalised status payload produced by a hook normalizer or the OSC projector.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusPayload {
    pub state: Option<AgentStatusState>,
    pub agent_type: Option<String>,
    pub prompt: Option<String>,
    pub tool_name: Option<String>,
    pub tool_input: Option<String>,
    pub last_assistant_message: Option<String>,
    pub model: Option<String>,
    pub provider_session: Option<String>,
    pub transcript_path: Option<String>,
    /// Workspace directory the event ran in (`cwd` in hook payloads).
    pub workspace: Option<String>,
    /// `monitoring`: background work keeps the row working after a turn boundary.
    pub working_mode: Option<String>,
    pub subagents: Vec<SubagentRow>,
    pub background_tasks: usize,
    /// A session start/end, not a turn verdict: settles without announcing a finish.
    pub session_boundary: bool,
    pub interrupted: bool,
    pub outcome: Option<AgentOutcome>,
    pub error: Option<String>,
}

impl StatusPayload {
    /// A plain state payload for `source`.
    pub fn state(state: AgentStatusState, agent_type: &str) -> Self {
        Self {
            state: Some(state),
            agent_type: Some(agent_type.to_owned()),
            ..Self::default()
        }
    }

    pub fn resolved_state(&self) -> Option<AgentStatusState> {
        self.state
    }

    /// True when child work holds the lead's done open (`monitoring` or live children).
    pub fn held_by_child_work(&self) -> bool {
        self.working_mode.as_deref() == Some("monitoring")
            || self
                .subagents
                .iter()
                .any(|child| child.state != AgentStatusState::Done)
    }
}

/// One hook event normalised into the status pipeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookUpdate {
    pub source: String,
    pub event_name: String,
    pub pane_key: String,
    pub payload: StatusPayload,
    /// The event opens a turn (prompt submit); late tool hooks after Stop never reopen it.
    pub opens_turn: bool,
    /// The event is a turn boundary (`Stop`, `StopFailure`).
    pub turn_boundary: bool,
}

/// A transition worth announcing to the user, after the quiet gates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusTransition {
    PromptSubmitted,
    TurnFinished,
    Errored,
    NeedsInput,
}

/// A settled event emitted by the store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusNotice {
    pub pane_key: String,
    pub agent_type: String,
    pub transition: StatusTransition,
    pub title: Option<String>,
    pub detail: Option<String>,
    pub outcome: Option<AgentOutcome>,
}

/// Sidebar/dashboard dot for one row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DotState {
    Working,
    NeedsYou,
    Done,
    Failed,
}

impl StatusPayload {
    /// Dot the sidebar, tab strip and dashboard draw for this payload.
    pub fn dot_state(&self) -> Option<DotState> {
        let state = self.state?;
        match state {
            AgentStatusState::Working => Some(DotState::Working),
            AgentStatusState::Waiting | AgentStatusState::Blocked => Some(DotState::NeedsYou),
            AgentStatusState::Done => Some(match self.outcome {
                Some(AgentOutcome::Failure | AgentOutcome::Interruption) => DotState::Failed,
                None if self.error.is_some() => DotState::Failed,
                _ => DotState::Done,
            }),
        }
    }
}

/// Protocol version carried in the endpoint file and detail rows.
pub const STATUS_HOOK_PROTOCOL_VERSION: u32 = 1;

/// Quiet gate constants from the reference lifecycle.
pub const AGENT_DONE_QUIET_MS: u64 = 1_500;
pub const AGENT_AUTH_BLOCK_QUIET_MS: u64 = 3_000;
/// How long a silent hook row keeps precedence before OSC 7501 takes the pane over.
pub const HOOK_SILENCE_BEFORE_PROGRAM_STATUS_FALLBACK_MS: u64 = 2 * 60 * 1000;
