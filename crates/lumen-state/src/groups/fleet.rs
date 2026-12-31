//! Agents: runs, CLI catalog, status, history and orchestration.

use std::cell::Cell;
use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;

use crate::agent_history;
use crate::agent_launch;
use crate::agent_status;
use crate::agents::AgentRun;
use crate::orchestration;

/// Agents: runs, CLI catalog, status, history and orchestration.
pub(crate) struct Fleet {
    /// Measured (content, visible) height of the worker sheet output, set by the view; 0 until reported.
    pub(crate) worker_sheet_metrics: Cell<(f32, f32)>,
    pub(crate) worker_sheet: Option<u32>,
    pub(crate) worker_sheet_scroll: f32,
    pub(crate) agents: Vec<AgentRun>,
    pub(crate) selected_agent: Option<u32>,
    /// The `/review` reviewer whose reply becomes review notes.
    pub(crate) review: Option<crate::git::agent_review::PendingReview>,
    agent_sessions: HashMap<u32, String>,
    agent_workspaces: HashMap<u32, PathBuf>,
    /// External CLI agent catalog: detection, launch settings, sessions and failures.
    pub(crate) agent_launch: agent_launch::AgentLaunchState,
    /// External agent status: hooks, OSC 7501, title/process fallback and installer state.
    pub(crate) agent_status: agent_status::AgentStatusTracker,
    /// External session history, usage rollups and rate-limit readings.
    pub(crate) agent_history: agent_history::AgentHistoryState,
    pub(crate) orchestration: orchestration::OrchestrationUi,
    agent_counter: u32,
}

impl Fleet {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            worker_sheet_metrics: Cell::new((0.0, 0.0)),
            worker_sheet: None,
            worker_sheet_scroll: 0.0,
            agents: Vec::new(),
            selected_agent: None,
            review: None,
            agent_sessions: HashMap::new(),
            agent_workspaces: HashMap::new(),
            agent_launch: agent_launch::AgentLaunchState::new(data_dir),
            agent_status: agent_status::AgentStatusTracker::new(data_dir),
            agent_history: agent_history::AgentHistoryState::default(),
            orchestration: orchestration::OrchestrationUi::default(),
            agent_counter: 0,
        }
    }

    /// The id of a new agent run.
    pub(crate) fn next_run_id(&mut self) -> u32 {
        self.agent_counter = self.agent_counter.saturating_add(1);
        self.agent_counter
    }

    /// Number the next run after `last` (scenes with fixed runs).
    pub(crate) fn continue_run_ids_after(&mut self, last: u32) {
        self.agent_counter = last;
    }

    /// The chat that spawned run `id`.
    pub(crate) fn chat_of(&self, id: u32) -> Option<&String> {
        self.agent_sessions.get(&id)
    }

    /// The folder run `id` works in.
    pub(crate) fn folder_of(&self, id: u32) -> Option<&PathBuf> {
        self.agent_workspaces.get(&id)
    }

    pub(crate) fn bind_chat(&mut self, id: u32, session: String) {
        self.agent_sessions.insert(id, session);
    }

    pub(crate) fn bind_folder(&mut self, id: u32, folder: PathBuf) {
        self.agent_workspaces.insert(id, folder);
    }

    pub(crate) fn take_chat(&mut self, id: u32) -> Option<String> {
        self.agent_sessions.remove(&id)
    }

    pub(crate) fn take_folder(&mut self, id: u32) -> Option<PathBuf> {
        self.agent_workspaces.remove(&id)
    }

    /// Forget the chat and folder of run `id`.
    pub(crate) fn unbind_run(&mut self, id: u32) {
        self.agent_sessions.remove(&id);
        self.agent_workspaces.remove(&id);
    }

    /// Drop every finished run together with its chat and folder.
    pub(crate) fn drop_finished_runs(&mut self) {
        self.agents.retain(|run| run.status.is_active());
        let active: HashSet<u32> = self.agents.iter().map(|run| run.id).collect();
        self.agent_sessions.retain(|id, _| active.contains(id));
        self.agent_workspaces.retain(|id, _| active.contains(id));
    }
}
