//! Agent dashboard: every workspace as a card grouped into state buckets (Needs you, Working,
//! Idle, Done), with manual bucket moves remembered for the session.

use std::collections::HashMap;

use lumen_core::timeutil::now_secs;

use crate::State;
use crate::types::{FocusArea, PickerKind};
use crate::workspaces::AgentMarkState;
use crate::workspaces::cleanup::age_label;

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

    pub fn next(self) -> Self {
        match self {
            Self::NeedsYou => Self::Working,
            Self::Working => Self::Idle,
            Self::Idle => Self::Done,
            Self::Done => Self::NeedsYou,
        }
    }

    pub fn previous(self) -> Self {
        match self {
            Self::NeedsYou => Self::Done,
            Self::Working => Self::NeedsYou,
            Self::Idle => Self::Working,
            Self::Done => Self::Idle,
        }
    }
}

/// One agent/workspace card on the board.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DashboardCard {
    pub path: String,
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
}

/// Dashboard state kept in `State`.
#[derive(Debug, Default)]
pub(crate) struct DashboardState {
    pub selected: Option<String>,
    pub overrides: HashMap<String, DashboardLane>,
    pub error: Option<String>,
}

impl State {
    /// Open the agent dashboard page.
    pub fn open_dashboard_page(&mut self) {
        self.exit_edit_mode();
        self.picker = PickerKind::None;
        self.picker_query.clear();
        self.searching = false;
        self.close_context_menu();
        self.pages.open(crate::pages::PageKind::Dashboard);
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
                    "Archived".to_owned()
                } else if row.sleeping {
                    "Sleeping".to_owned()
                } else {
                    lane.label().to_owned()
                };
                let agent_detail = if row.agents > 0 {
                    let noun = if row.agents == 1 { "agent" } else { "agents" };
                    format!("{} {noun}", row.agents)
                } else if !row.status.is_empty() {
                    row.status.clone()
                } else {
                    "No active agent".to_owned()
                };
                let branch = if row.branch.is_empty() {
                    "detached".to_owned()
                } else {
                    row.branch.clone()
                };
                let detail = format!("{branch} · {} · {agent_detail}", group.name);
                let activity = row
                    .activity
                    .or(row.last_commit)
                    .map_or_else(|| "no activity".to_owned(), |ts| age_label(now, ts));
                out.push(DashboardCard {
                    path: row.path.clone(),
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

    /// Move the card at `path` one bucket right (`delta > 0`) or left (`delta < 0`).
    pub fn dashboard_move(&mut self, path: &str, delta: i32) -> bool {
        let Some(card) = self
            .dashboard_cards()
            .into_iter()
            .find(|card| card.path == path)
        else {
            return false;
        };
        if card.archived {
            return false;
        }
        let next = if delta < 0 {
            card.lane.previous()
        } else {
            card.lane.next()
        };
        self.dashboard_move_to(path, next)
    }

    /// Return a card to the bucket its live agent state derives.
    pub fn dashboard_reset_card(&mut self, path: &str) -> bool {
        self.pages.dashboard.overrides.remove(path);
        self.pages.dashboard.selected = Some(path.to_owned());
        true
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
        let cards = self.dashboard_cards();
        if let Some(card) = cards
            .iter()
            .find(|card| card.lane == DashboardLane::Working)
        {
            let path = card.path.clone();
            self.dashboard_select(Some(path.clone()));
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

    #[test]
    fn dragging_a_dashboard_card_to_another_lane_overrides_its_bucket() {
        use crate::Board;
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-dashboard", "drag");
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
        state.hovered = Some("dashboard.column.done".to_owned());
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

    #[test]
    fn dashboard_groups_workspaces_and_moves_between_buckets() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-dashboard", "dashboard");
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(dir.as_ref());
        state.scene_workspaces();
        state.open_dashboard_page();
        let cards = state.dashboard_cards();
        assert!(!cards.is_empty());
        let target = cards
            .iter()
            .find(|card| !card.archived && card.lane != DashboardLane::Done)
            .cloned()
            .expect("movable card");
        assert!(state.dashboard_move(&target.path, 1));
        let moved = state
            .dashboard_cards()
            .into_iter()
            .find(|card| card.path == target.path)
            .expect("card");
        assert_eq!(moved.lane, target.lane.next());
        assert!(moved.moved);
        assert!(state.dashboard_reset_card(&target.path));
        let reset = state
            .dashboard_cards()
            .into_iter()
            .find(|card| card.path == target.path)
            .expect("card");
        assert_eq!(reset.lane, target.lane);
        assert!(!reset.moved);
    }
}
