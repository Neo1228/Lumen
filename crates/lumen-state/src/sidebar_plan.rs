//! What the sidebar shows at a given height; shared by the view (rendering) and the wheel clamp.

use lumen_core::layout::{self, session_slots};

use crate::State;
use crate::model::RoleKind;
use crate::status;

/// Main-agent card heights: title row only vs title + status line.
const AGENT_CARD_TITLE_H: f32 = 24.0;
const AGENT_CARD_DETAIL_H: f32 = 44.0;
/// Most recent tool notes the activity block draws from.
const RECENT_TOOLS_MAX: usize = 8;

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
        layout::page_view_height(self.viewport.1.max(640.0)).max(200.0)
    }

    fn agent_card_height(&self) -> f32 {
        let label = if !self.pending_approvals().is_empty() {
            status::CARD_WAITING_FOR_APPROVAL
        } else if self.busy() {
            status::CARD_THINKING
        } else if self.active_agents() > 0 {
            status::CARD_AGENTS_RUNNING
        } else if self.is_active() {
            status::CARD_WORKING
        } else {
            status::READY
        };
        let redundant = self.status.text().eq_ignore_ascii_case(status::READY)
            || self.status.text().eq_ignore_ascii_case(label);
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
        let mut fixed_h = 32.0 + self.agent_card_height() + 8.0 + 8.0;
        if self.searching {
            fixed_h += 36.0;
        }
        if has_checkpoint {
            fixed_h += 31.0;
        }
        if show_agents {
            fixed_h += 42.0 + agent_rows as f32 * 46.0 + if show_detail { 84.0 } else { 0.0 };
        }
        if show_activity {
            fixed_h += 42.0 + activity_rows as f32 * 26.0;
        }
        // The workspace list sits above the agents: its header, lines and note row.
        let workspaces = self.workspace_section(height);
        if let Some(section) = &workspaces {
            fixed_h += section.height;
        }
        let workspace_children = workspaces.as_ref().map_or(0, |section| section.children());
        let base_children =
            6 + usize::from(has_checkpoint) + agent_block + activity_block + workspace_children;
        let (session_slots, show_overflow) = session_slots(
            self.filtered_sessions().len(),
            base_children,
            fixed_h,
            height,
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
