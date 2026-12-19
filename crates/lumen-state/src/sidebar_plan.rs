//! What the sidebar shows at a given height; shared by the view (rendering) and the wheel clamp.

use lumen_core::layout::{self, session_slots_sized};

use crate::State;
use crate::model::RoleKind;
use crate::status;

/// Main-agent card heights: title row only vs title + status line.
const AGENT_CARD_TITLE_H: f32 = 24.0;
const AGENT_CARD_DETAIL_H: f32 = 44.0;
/// Most recent tool notes the activity block draws from.
const RECENT_TOOLS_MAX: usize = 8;
/// Workspace section header and its loading/empty note row.
const WORKSPACE_HEADER_H: f32 = 36.0;
const WORKSPACE_NOTE_H: f32 = 28.0;

/// Dense windows trim the agent and activity lists; as many session rows as fit are kept
/// (the rest scroll behind a "more" row).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SidebarPlan {
    pub max_agents: usize,
    pub max_activity: usize,
    pub show_agents: bool,
    pub show_detail: bool,
    pub show_activity: bool,
    pub session_slots: usize,
    pub show_overflow: bool,
}

impl State {
    /// Height of the sidebar column (and the rail beside it) for the current window: the one
    /// source for the view and for the scroll clamp.
    pub fn sidebar_height(&self) -> f32 {
        self.page_view_h().max(0.0)
    }

    fn agent_card_height(&self) -> f32 {
        let label = if !self.pending_approvals().is_empty() {
            status::card_waiting_for_approval()
        } else if self.busy() {
            status::card_thinking()
        } else if self.active_agents() > 0 {
            status::card_agents_running()
        } else if self.is_active() {
            status::card_working()
        } else {
            status::ready_text()
        };
        let ready = status::ready_text();
        let redundant = self.status.text().eq_ignore_ascii_case(&ready)
            || self.status.text().eq_ignore_ascii_case(&label);
        if !redundant || !self.diagnostics.is_empty() {
            AGENT_CARD_DETAIL_H
        } else {
            AGENT_CARD_TITLE_H
        }
    }

    /// Tool notes of the newest assistant message that has any (capped), for the Activity block.
    fn recent_tool_count(&self) -> usize {
        let Some(session) = self.active_session() else {
            return 0;
        };
        let mut count = 0usize;
        for msg in session.messages.iter().rev() {
            if msg.role != RoleKind::Assistant {
                continue;
            }
            count += msg.tools.len().min(RECENT_TOOLS_MAX - count);
            if count >= RECENT_TOOLS_MAX || !msg.tools.is_empty() {
                break;
            }
        }
        count
    }

    /// The sidebar layout for a column `height` tall.
    pub fn sidebar_plan(&self, height: f32) -> SidebarPlan {
        let dense = height < 720.0;
        let compact = height < 820.0;
        let max_agents = if dense {
            1
        } else if compact {
            2
        } else {
            3
        };
        let max_activity = if dense {
            1
        } else if compact {
            2
        } else {
            4
        };
        let show_agents = !self.agents.is_empty();
        let agent_rows = self.agents.len().min(max_agents);
        let show_detail = !compact && show_agents && self.selected_run().is_some();
        let tools = self.recent_tool_count();
        let show_activity = show_agents && self.active_agents() > 0 && tools > 0;
        let activity_rows = tools.min(max_activity);
        let has_checkpoint = self
            .active_workspace_meta()
            .is_some_and(|meta| !meta.comment.is_empty() || !meta.status.is_empty());
        let agent_block = if show_agents {
            1 + agent_rows + usize::from(show_detail)
        } else {
            0
        };
        let activity_block = if show_activity { 1 + activity_rows } else { 0 };
        let compact_density = self.settings_ui.prefs.is_compact();
        let agent_row_h = if compact_density { 38.0 } else { 46.0 };
        let activity_row_h = if compact_density { 22.0 } else { 26.0 };
        let search_h = if compact_density { 28.0 } else { 32.0 };
        let mut fixed_h = search_h + self.agent_card_height() + 8.0 + 8.0;
        if has_checkpoint {
            fixed_h += 31.0;
        }
        if show_agents {
            fixed_h +=
                42.0 + agent_rows as f32 * agent_row_h + if show_detail { 84.0 } else { 0.0 };
        }
        if show_activity {
            fixed_h += 42.0 + activity_rows as f32 * activity_row_h;
        }
        // The workspace list sits above the agents: its header, lines and note row.
        let workspaces = self.workspace_section(height);
        let workspace_scanning = workspaces.is_none() && self.workspace_list_view().scanning;
        if let Some(section) = &workspaces {
            fixed_h += section.height;
        } else if workspace_scanning {
            fixed_h += WORKSPACE_HEADER_H + WORKSPACE_NOTE_H;
        }
        let workspace_children = workspaces.as_ref().map_or_else(
            || usize::from(workspace_scanning) * 2,
            |section| section.children(),
        );
        let base_children =
            6 + usize::from(has_checkpoint) + agent_block + activity_block + workspace_children;
        let (row_h, overflow_h) = if compact_density {
            (
                layout::SIDEBAR_SESSION_ROW_H_COMPACT,
                layout::SIDEBAR_OVERFLOW_ROW_H_COMPACT,
            )
        } else {
            (
                layout::SIDEBAR_SESSION_ROW_H,
                layout::SIDEBAR_OVERFLOW_ROW_H,
            )
        };
        let (session_slots, show_overflow) = session_slots_sized(
            self.filtered_sessions().len(),
            base_children,
            fixed_h,
            height,
            row_h,
            overflow_h,
        );
        SidebarPlan {
            max_agents,
            max_activity,
            show_agents,
            show_detail,
            show_activity,
            session_slots,
            show_overflow,
        }
    }

    /// The plan for the sidebar as the view draws it: the view and the wheel clamp both read it,
    /// so the rows drawn and the rows the list can scroll over never disagree.
    pub fn current_sidebar_plan(&self) -> SidebarPlan {
        self.sidebar_plan(self.sidebar_height())
    }

    /// Farthest the session list scrolls: sessions beyond the rows the sidebar can show.
    pub(super) fn max_sidebar_scroll(&self) -> usize {
        let slots = self.current_sidebar_plan().session_slots;
        self.filtered_sessions().len().saturating_sub(slots)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_field_does_not_steal_a_session_slot() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-sidebar", "plan");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.handle_resize(900.0, 660.0);
        for _ in 0..10 {
            state.new_session();
        }
        let before = state.sidebar_plan(state.sidebar_height());
        state.start_search();
        let after = state.sidebar_plan(state.sidebar_height());
        assert_eq!(
            before, after,
            "the search field keeps its fixed height; starting a search adds no child"
        );
    }
}
