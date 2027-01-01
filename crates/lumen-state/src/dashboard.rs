//! Agent dashboard: every workspace as a card grouped into state buckets (Needs you, Working,
//! Idle, Done), with manual bucket moves remembered for the session.

pub(crate) mod agent_rows;

use std::collections::HashMap;
use std::path::Path;

use lumen_core::timeutil::now_secs;
use lumen_provider::{ApprovalDecision, ApprovalKind};

pub use self::agent_rows::{DASHBOARD_AGENT_ROWS_SHOWN, DashboardAgentRow};

use crate::approvals::{MAIN_TURN_OWNER, Owner, PendingApproval};
use crate::types::FocusArea;
use crate::workspaces::AgentMarkState;
use crate::workspaces::cleanup::age_label;
use crate::{DotState, State};

/// Columns of the dashboard board, left to right.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DashboardLane {
    #[default]
    NeedsYou,
    Working,
    Idle,
    Done,
}

impl DashboardLane {
    pub const ALL: [Self; 4] = [Self::NeedsYou, Self::Working, Self::Idle, Self::Done];

    pub const fn key(self) -> &'static str {
        match self {
            Self::NeedsYou => "needs_you",
            Self::Working => "working",
            Self::Idle => "idle",
            Self::Done => "done",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::Working => "Working",
            Self::Idle => "Idle",
            Self::Done => "Done",
        }
    }
}

/// Menu key of a card's lane menu: the prefix and the workspace path.
pub(crate) const LANE_MENU_PREFIX: &str = "dashboard.lanes.";

/// One agent/workspace card on the board.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DashboardCard {
    pub path: String,
    /// Main checkout of the card's project (the project filter matches it).
    pub root: String,
    pub name: String,
    pub repo: String,
    pub branch: String,
    pub lane: DashboardLane,
    /// `Needs you`, `Working`, `Idle`, `Done` or the sleep/archive state.
    pub status_label: String,
    pub detail: String,
    pub activity: String,
    pub unread: bool,
    pub busy: bool,
    pub agents: usize,
    pub sleeping: bool,
    pub archived: bool,
    /// Manual lane override is active for this card.
    pub moved: bool,
    /// The agents of the workspace, one row each (waiting first).
    pub agent_rows: Vec<DashboardAgentRow>,
    /// Every agent row is shown, not just the first few.
    pub agents_expanded: bool,
    /// Something here waits for the user, whatever bucket the card was moved to.
    pub needs_you: bool,
    /// Seconds the longest-waiting request has waited, when known.
    pub waited_secs: Option<u64>,
    /// The oldest tool call of this workspace waiting for an answer.
    pub approval: Option<CardApproval>,
}

/// A waiting tool call shown on its card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardApproval {
    pub id: u64,
    pub tool: String,
    pub detail: String,
    /// A plain, low-risk tool call: it may be approved from the card itself.
    pub simple: bool,
}

/// Dashboard state kept in `State`.
#[derive(Debug, Default)]
pub(crate) struct DashboardState {
    pub selected: Option<String>,
    /// Typed search over names, branches, projects and states.
    pub query: String,
    /// Project (main checkout path) the board is limited to.
    pub project: Option<String>,
    pub overrides: HashMap<String, DashboardLane>,
    pub error: Option<String>,
    /// Cards showing all their agent rows.
    pub expanded: std::collections::HashSet<String>,
    /// Scenes seed how long a card has waited (there is no live request behind it).
    pub seeded_waits: HashMap<String, u64>,
}

impl State {
    /// Open the agent dashboard page.
    pub fn open_dashboard_page(&mut self) {
        self.exit_edit_mode();
        self.palette.close();
        self.chats.searching = false;
        self.close_context_menu();
        self.route_to_page(crate::PageKind::Dashboard);
        self.set_focus(FocusArea::Chat);
        self.save();
    }

    pub fn dashboard_selected(&self) -> Option<&str> {
        self.pages.dashboard.selected.as_deref()
    }

    pub fn dashboard_select(&mut self, path: Option<String>) {
        self.pages.dashboard.selected = path;
    }

    /// Every workspace card with the bucket it currently sits in.
    pub fn dashboard_cards(&self) -> Vec<DashboardCard> {
        let now = now_secs();
        let approvals = self.pending_approvals();
        let mut out = Vec::new();
        for group in self.workspace_list_view().groups {
            for row in group.rows {
                let mut lane = if row.needs_you
                    || row
                        .marks
                        .iter()
                        .any(|mark| mark.state == AgentMarkState::Waiting)
                {
                    DashboardLane::NeedsYou
                } else if row.busy
                    || row.agents > 0
                    || row
                        .marks
                        .iter()
                        .any(|mark| mark.state == AgentMarkState::Working)
                {
                    DashboardLane::Working
                } else if row.unread
                    || row
                        .marks
                        .iter()
                        .any(|mark| mark.state == AgentMarkState::Failed)
                {
                    DashboardLane::Done
                } else {
                    DashboardLane::Idle
                };
                let moved =
                    if let Some(override_lane) = self.pages.dashboard.overrides.get(&row.path) {
                        lane = *override_lane;
                        true
                    } else {
                        false
                    };
                let status_label = if row.archived {
                    lumen_i18n::tr("cleanup.tag.archived")
                } else if row.sleeping {
                    lumen_i18n::tr("state.lane.sleeping")
                } else if lane.label() == "Idle" {
                    lumen_i18n::tr("state.lane.idle")
                } else {
                    lumen_i18n::tr_source(lane.label())
                };
                let agent_rows = self.dashboard_agent_rows(&row.path, &row.marks);
                // Built-in runs and terminal agents alike count while they work or wait.
                let live = agent_rows
                    .iter()
                    .filter(|agent| {
                        matches!(
                            agent.state,
                            AgentMarkState::Working | AgentMarkState::Waiting
                        )
                    })
                    .map(|agent| agent.count)
                    .sum::<usize>()
                    .max(row.agents);
                let agent_detail = if live > 0 {
                    let id = if live == 1 {
                        "korean.dashboard.agent"
                    } else {
                        "agents.others_n"
                    };
                    lumen_i18n::tr_with(id, &[("n", &live)])
                } else if !row.status.is_empty() {
                    row.status.clone()
                } else {
                    lumen_i18n::tr("state.lane.no_agent")
                };
                let branch = if row.branch.is_empty() {
                    lumen_i18n::tr_source("detached")
                } else {
                    row.branch.clone()
                };
                let detail = format!("{branch} · {} · {agent_detail}", group.name);
                let activity = row.activity.or(row.last_commit).map_or_else(
                    || lumen_i18n::tr_source("no activity"),
                    |ts| age_label(now, ts),
                );
                let needs_you = row.needs_you
                    || row
                        .marks
                        .iter()
                        .any(|mark| mark.state == AgentMarkState::Waiting);
                let (approval, waited_secs) =
                    self.card_waiting(&row.path, row.active, &approvals, now);
                let waited_secs = waited_secs.filter(|_| needs_you);
                out.push(DashboardCard {
                    agent_rows,
                    needs_you,
                    waited_secs,
                    approval,
                    agents_expanded: self.pages.dashboard.expanded.contains(&row.path),
                    path: row.path.clone(),
                    root: group.root.clone(),
                    name: row.name.clone(),
                    repo: group.name.clone(),
                    branch: row.branch.clone(),
                    lane,
                    status_label,
                    detail,
                    activity,
                    unread: row.unread,
                    busy: row.busy,
                    agents: row.agents,
                    sleeping: row.sleeping,
                    archived: row.archived,
                    moved,
                });
            }
        }
        out
    }

    /// The oldest tool call waiting in the workspace at `path`, and how long its longest-waiting
    /// request (a call here, or a terminal agent's) has waited.
    fn card_waiting(
        &self,
        path: &str,
        active: bool,
        approvals: &[std::sync::Arc<PendingApproval>],
        now: u64,
    ) -> (Option<CardApproval>, Option<u64>) {
        let waiting = approvals.iter().filter(|pending| match pending.owner {
            Owner::Turn(id) => self
                .chat
                .turn
                .turn(id)
                .map(|(_, run)| run.cwd.as_path())
                .filter(|at| self.lists_worktree(at))
                .map_or(active, |at| at == Path::new(path)),
            Owner::Agent(id) => self
                .fleet
                .folder_of(id)
                .is_some_and(|at| at.as_path() == Path::new(path)),
        });
        let approval = waiting.clone().next().map(|pending| CardApproval {
            id: pending.id,
            tool: pending.tool.clone(),
            detail: pending.detail.clone(),
            simple: self.approval_is_simple(pending),
        });
        let since = waiting
            .filter_map(|pending| self.chat.approval.gate.raised_at(pending.id))
            .chain(
                self.agent_status_rows_for_workspace(path)
                    .iter()
                    .filter(|status| status.dot_state() == Some(DotState::NeedsYou))
                    .map(|status| status.state_started_at / 1000),
            )
            .min();
        let waited = self
            .pages
            .dashboard
            .seeded_waits
            .get(path)
            .copied()
            .or_else(|| since.map(|at| now.saturating_sub(at)));
        (approval, waited)
    }

    /// The search text over the board.
    pub fn dashboard_query(&self) -> &str {
        &self.pages.dashboard.query
    }

    pub fn dashboard_set_query(&mut self, text: &str) {
        self.pages.dashboard.query = text.chars().take(200).collect();
    }

    /// The project the board is limited to, as its main checkout path.
    pub fn dashboard_project(&self) -> Option<&str> {
        self.pages.dashboard.project.as_deref()
    }

    /// Whether a search or project filter narrows the board.
    pub fn dashboard_filtered(&self) -> bool {
        !self.pages.dashboard.query.trim().is_empty() || self.pages.dashboard.project.is_some()
    }

    /// Step the project filter: all projects, then each project with a card, then all again.
    pub fn dashboard_cycle_project(&mut self) {
        let mut roots: Vec<String> = Vec::new();
        for card in self.dashboard_cards() {
            if !roots.contains(&card.root) {
                roots.push(card.root);
            }
        }
        let next = match self.pages.dashboard.project.as_deref() {
            None => roots.first().cloned(),
            Some(current) => roots
                .iter()
                .position(|root| root == current)
                .and_then(|at| roots.get(at + 1).cloned()),
        };
        self.pages.dashboard.project = next;
    }

    pub fn dashboard_clear_filters(&mut self) {
        self.pages.dashboard.query.clear();
        self.pages.dashboard.project = None;
    }

    /// The cards the board shows: every card that matches the search and the project filter.
    pub fn dashboard_visible_cards(&self) -> Vec<DashboardCard> {
        let query = self.pages.dashboard.query.trim().to_lowercase();
        let project = self.pages.dashboard.project.as_deref();
        self.dashboard_cards()
            .into_iter()
            // A filter narrows the board but never hides a card that needs you.
            .filter(|card| card.needs_you || project.is_none_or(|root| card.root == root))
            .filter(|card| {
                card.needs_you
                    || query.is_empty()
                    || [
                        &card.name,
                        &card.branch,
                        &card.repo,
                        &card.status_label,
                        &card.detail,
                    ]
                    .iter()
                    .any(|field| field.to_lowercase().contains(&query))
                    || card.agent_rows.iter().any(|agent| {
                        [&agent.name, &agent.model, &agent.preview]
                            .iter()
                            .any(|field| field.to_lowercase().contains(&query))
                    })
            })
            .collect()
    }

    /// Move the card at `path` to `lane` (the board's bucket move action).
    pub fn dashboard_move_to(&mut self, path: &str, lane: DashboardLane) -> bool {
        if !self.dashboard_cards().iter().any(|card| card.path == path) {
            return false;
        }
        self.pages.dashboard.overrides.insert(path.to_owned(), lane);
        self.pages.dashboard.selected = Some(path.to_owned());
        self.pages.dashboard.error = None;
        true
    }

    /// Return a card to the bucket its live agent state derives.
    pub fn dashboard_reset_card(&mut self, path: &str) -> bool {
        self.pages.dashboard.overrides.remove(path);
        self.pages.dashboard.selected = Some(path.to_owned());
        true
    }

    /// A shell command of literal words with no high-risk part, asking for nothing beyond the
    /// run itself.
    fn approval_is_simple(&self, pending: &PendingApproval) -> bool {
        let extra = self.chat.approval.gate.extra(pending.id);
        pending.preview.is_none()
            && extra.kind == ApprovalKind::Tool
            && !extra.context.explicit
            && !extra.context.network
            && !extra.context.leaves
            && extra.context.secrets.is_empty()
            && lumen_provider::approval_risk::allows_one_click(&pending.tool, &pending.detail)
    }

    /// Approve request `id` from its card. Refused unless it is still a simple one.
    pub fn dashboard_approve(&mut self, id: u64) -> bool {
        let simple = self
            .pending_approvals()
            .iter()
            .any(|pending| pending.id == id && self.approval_is_simple(pending));
        if simple {
            self.decide_approval(id, ApprovalDecision::Approve);
        }
        simple
    }

    /// Open the workspace of a card.
    pub fn dashboard_open(&mut self, path: &str) -> bool {
        if !self.dashboard_cards().iter().any(|card| card.path == path) {
            return false;
        }
        self.close_page();
        self.open_workspace_row(path);
        true
    }
}

/// Deterministic dashboard scene: seeded workspaces grouped into buckets with one moved card.
impl State {
    pub(crate) fn scene_dashboard(&mut self) {
        self.scene_workspaces();
        self.pin_scene_clock(1_797_781_320);
        self.open_dashboard_page();
        if let Ok(mut inner) = self.chat.approval.gate.inner.lock() {
            inner.pending.push(std::sync::Arc::new(PendingApproval {
                id: 1,
                tool: "run_command".into(),
                detail: "cargo test --offline".into(),
                preview: None,
                owner: MAIN_TURN_OWNER,
            }));
        }
        let waiting: Vec<String> = self
            .dashboard_cards()
            .into_iter()
            .filter(|card| card.needs_you)
            .map(|card| card.path)
            .collect();
        for (at, path) in waiting.into_iter().enumerate() {
            let waited = 300 + 420 * at as u64;
            self.pages.dashboard.seeded_waits.insert(path, waited);
        }
        let cards = self.dashboard_cards();
        if let Some(card) = cards
            .iter()
            .find(|card| card.lane == DashboardLane::Working)
        {
            let path = card.path.clone();
            self.dashboard_select(Some(path));
        }
        if let Some(card) = cards
            .iter()
            .find(|card| card.lane == DashboardLane::Idle && !card.archived && !card.sleeping)
        {
            let path = card.path.clone();
            self.dashboard_move_to(&path, DashboardLane::Done);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::State;

    fn waiting_state(tool: &str, detail: &str) -> (lumen_common::testutil::TestDir, State, u64) {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-dashboard", "approve");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(dir.as_ref());
        state.scene_workspaces();
        state.open_dashboard_page();
        let id = 7;
        {
            let mut inner = state.chat.approval.gate.inner.lock().expect("gate");
            inner.raised.insert(id, now_secs() - 90);
            inner.pending.push(std::sync::Arc::new(PendingApproval {
                id,
                tool: tool.to_owned(),
                detail: detail.to_owned(),
                preview: None,
                owner: MAIN_TURN_OWNER,
            }));
        }
        (dir, state, id)
    }

    fn card_with_approval(state: &State, id: u64) -> DashboardCard {
        state
            .dashboard_cards()
            .into_iter()
            .find(|card| card.approval.as_ref().is_some_and(|call| call.id == id))
            .expect("card of the open workspace")
    }

    #[test]
    fn a_simple_request_is_approved_from_its_card_and_shows_its_wait() {
        let (_dir, mut state, id) = waiting_state("run_command", "cargo test");
        let card = card_with_approval(&state, id);
        assert!(card.needs_you);
        assert!(card.approval.is_some_and(|call| call.simple));
        assert!(card.waited_secs.is_some_and(|secs| secs >= 90));
        assert!(state.dashboard_approve(id));
        assert!(state.pending_approvals().is_empty());
        // No internal number reaches the status line.
        assert_eq!(state.status, "Approved the tool call");
    }

    #[test]
    fn an_inbox_filter_keeps_an_unread_request_that_still_waits() {
        let (_dir, mut state, id) = waiting_state("run_command", "cargo test");
        state.push_inbox("Approval needed", "cargo test", "approval", "");
        state.set_inbox_filter(crate::InboxFilter::Error);
        let listed = state.inbox_filtered().len();
        assert_eq!(listed, 1);
        state.decide_approval(id, ApprovalDecision::Deny);
        assert!(
            state
                .inbox_filtered()
                .iter()
                .all(|(_, entry)| entry.kind != "approval")
        );
    }

    #[test]
    fn a_high_risk_request_cannot_be_approved_from_the_card() {
        let (_dir, mut state, id) = waiting_state("run_command", "sudo rm -rf /");
        let card = card_with_approval(&state, id);
        assert!(card.approval.is_some_and(|call| !call.simple));
        assert!(!state.dashboard_approve(id));
        assert_eq!(state.pending_approvals().len(), 1);
    }

    #[test]
    fn a_command_that_cannot_be_read_is_not_approved_from_its_card() {
        for (tool, detail) in [
            ("run_command", "run_command echo $(date)"),
            ("Bash", "echo 'a b'"),
            ("mcp__server__tool", "mcp__server__tool {}"),
        ] {
            let (_dir, mut state, id) = waiting_state(tool, detail);
            assert!(!state.dashboard_approve(id), "{detail}");
        }
    }

    #[test]
    fn filters_never_hide_a_card_that_needs_you() {
        let (_dir, mut state, id) = waiting_state("run_command", "cargo test");
        state.dashboard_set_query("nothing matches this text");
        let shown = state.dashboard_visible_cards();
        assert!(shown.iter().all(|card| card.needs_you));
        assert!(
            shown
                .iter()
                .any(|card| card.approval.as_ref().is_some_and(|call| call.id == id))
        );
    }

    #[test]
    fn dragging_a_dashboard_card_to_another_lane_overrides_its_bucket() {
        use crate::Board;
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-dashboard", "drag");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(dir.as_ref());
        state.scene_workspaces();
        state.open_dashboard_page();
        let card = state
            .dashboard_cards()
            .into_iter()
            .find(|card| !card.archived && card.lane != DashboardLane::Done)
            .expect("movable card");
        state.kanban_reset(Board::Dashboard);
        state.kanban_card(
            "dashboard.card.0",
            Board::Dashboard,
            card.lane.key(),
            &card.path,
        );
        state.kanban_lane("dashboard.column.done", Board::Dashboard, "done");
        state.handle_pointer_down(5.0, 5.0, Some("dashboard.card.0".to_owned()));
        state.frame.hovered = Some("dashboard.column.done".to_owned());
        state.handle_pointer_move(5.0, 120.0);
        assert_eq!(
            state.kanban_drag().and_then(|view| view.over).as_deref(),
            Some("done")
        );
        state.handle_pointer_up(5.0, 120.0, Some("dashboard.column.done".to_owned()));
        let moved = state
            .dashboard_cards()
            .into_iter()
            .find(|other| other.path == card.path)
            .expect("card");
        assert_eq!(moved.lane, DashboardLane::Done);
        assert!(moved.moved);
        assert!(!state.kanban_move(Board::Dashboard, &card.path, "nonsense"));
    }
}
