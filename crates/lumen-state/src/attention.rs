//! "Go to next agent that needs you": walk the pending decisions and waiting agents.

use crate::State;
use crate::status::StatusMessage;

/// Last component of a workspace path, for text that must not show the whole path.
pub(crate) fn folder_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// One place a decision waits.
#[derive(Clone, PartialEq, Eq)]
enum Waiting {
    /// A session id or an agent-pane notification target.
    Target(String),
    /// A workspace path.
    Workspace(String),
}

impl State {
    /// What the chat at `index` is doing, for its row and tab: `None` when idle and fine.
    #[must_use]
    pub fn session_state(&self, index: usize) -> Option<crate::workspaces::AgentMarkState> {
        use crate::workspaces::AgentMarkState;
        let session = self.sessions.get(index)?;
        let in_turn = self.turn.slot().is_some_and(|(at, _)| at == index);
        let pending = self.pending_approvals();
        let asked = pending.iter().any(|item| {
            self.agent_sessions
                .get(&item.owner)
                .cloned()
                .or_else(|| self.notify.approval_session(item.id))
                .is_some_and(|id| id == session.id)
        });
        if asked || in_turn && !pending.is_empty() {
            Some(AgentMarkState::Waiting)
        } else if in_turn {
            Some(AgentMarkState::Working)
        } else {
            session
                .messages
                .last()
                .is_some_and(|msg| msg.error)
                .then_some(AgentMarkState::Failed)
        }
    }

    fn waiting_places(&self) -> Vec<Waiting> {
        let mut places = Vec::new();
        let mut covered = Vec::new();
        for item in self.pending_approvals() {
            let session = self
                .agent_sessions
                .get(&item.owner)
                .cloned()
                .or_else(|| self.notify.approval_session(item.id));
            if let Some(session) = session {
                places.push(Waiting::Target(session));
            }
            let cwd = self.agent_workspaces.get(&item.owner).unwrap_or(&self.cwd);
            covered.push(cwd.to_string_lossy().into_owned());
        }
        for row in self.agent_status.store.rows() {
            if !row
                .state()
                .is_some_and(crate::agent_status::AgentStatusState::needs_you)
            {
                continue;
            }
            let workspace = row.workspace.clone().or_else(|| {
                self.agent_status
                    .pane_workspace(&row.pane_key)
                    .map(str::to_owned)
            });
            if let Some(workspace) = workspace {
                places.push(Waiting::Target(crate::dashboard::agent_rows::pane_target(
                    &workspace,
                    &row.pane_key,
                )));
                covered.push(workspace);
            }
        }
        for row in self
            .workspace_list_view()
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
        {
            if row.needs_you && !covered.contains(&row.path) {
                places.push(Waiting::Workspace(row.path));
            }
        }
        let mut unique: Vec<Waiting> = Vec::new();
        for place in places {
            if !unique.contains(&place) {
                unique.push(place);
            }
        }
        unique
    }

    /// Open the next place that waits for the user, after the one opened last.
    pub fn next_waiting_agent(&mut self) {
        let places = self.waiting_places();
        let keys: Vec<String> = places
            .iter()
            .map(|place| match place {
                Waiting::Target(target) => target.clone(),
                Waiting::Workspace(path) => path.clone(),
            })
            .collect();
        let next = self
            .notify
            .last_waiting
            .as_ref()
            .and_then(|last| keys.iter().position(|key| key == last))
            .map_or(0, |at| (at + 1) % keys.len().max(1));
        let Some(place) = places.get(next) else {
            self.status = StatusMessage::info(crate::i18n::tr("chat_agents.nothing_waiting"));
            return;
        };
        self.notify.last_waiting = keys.get(next).cloned();
        self.close_nav_overlay();
        match place {
            Waiting::Target(target) => {
                if !self.open_notice_target(target) {
                    self.report_missing_target();
                }
            }
            Waiting::Workspace(path) => self.open_workspace_row(path),
        }
    }
}
