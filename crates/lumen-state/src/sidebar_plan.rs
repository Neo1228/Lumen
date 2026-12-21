//! What the sidebar shows at a given height; shared by the view (rendering) and the wheel clamp.

use lumen_core::layout::{self, session_slots_sized};

use crate::State;
use crate::workspaces::{SidebarSection, WORKSPACE_HEADER_H, WORKSPACE_NOTE_H};

/// Height of the agents block: 8px, the 32px header, 8px and the 1px rule.
const AGENTS_BLOCK_H: f32 = 49.0;
/// Height of the Sessions header band: 4px and the 32px header.
const SESSIONS_HEAD_H: f32 = 36.0;
/// Height of the search field and of the checklist row, and the gap between them.
const NAV_ROW_H: f32 = 31.5;
const NAV_ROW_GAP: f32 = 1.0;

/// Dense windows trim the agent and activity lists; as many session rows as fit are kept
/// (the rest scroll behind a "more" row).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SidebarPlan {
    pub max_agents: usize,
    pub max_activity: usize,
    pub show_agents: bool,
    pub show_detail: bool,
    pub show_activity: bool,
    pub agents_collapsed: bool,
    pub activity_collapsed: bool,
    pub sessions_collapsed: bool,
    pub session_slots: usize,
    pub show_overflow: bool,
}

impl State {
    /// Height of the sidebar column (and the rail beside it) for the current window: the one
    /// source for the view and for the scroll clamp.
    pub fn sidebar_height(&self) -> f32 {
        self.page_view_h().max(0.0)
    }

    /// Which optional rail buttons fit a rail `height` tall: `[tasks, automations, reveal,
    /// usage]`. The four fixed buttons (sessions, inbox, more, settings) always stay; the rest
    /// fold into the More menu from the end, so the column never runs under the status bar.
    pub fn rail_shown(&self, height: f32) -> [bool; 7] {
        // Rail padding 8 + 4, 28px buttons 14px apart (the spacer adds one gap).
        let slots = (((height - 12.0) / 42.0).floor().max(0.0)) as usize;
        let mut extras = slots.saturating_sub(4);
        let prefs = self.pane_prefs();
        let wanted = [
            prefs.show_tasks_button,
            prefs.show_automations_button,
            prefs.show_artifacts_button,
            prefs.show_skills_button,
            prefs.show_plugins_button,
            prefs.show_mobile_button,
            true,
        ];
        let mut shown = [false; 7];
        for (slot, want) in wanted.into_iter().enumerate() {
            if want && extras > 0 {
                shown[slot] = true;
                extras -= 1;
            }
        }
        shown
    }

    /// Height of the update pill row under the session list; `0` while there is no pill.
    pub fn sidebar_footer_height(&self) -> f32 {
        if self.update_pill().is_some() {
            crate::platform::PILL_ROW_H
        } else {
            0.0
        }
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
        let show_agents = !self.agents.is_empty();
        let agents_collapsed =
            show_agents && self.sidebar_section_collapsed(SidebarSection::Agents);
        let sessions_collapsed = self.sidebar_section_collapsed(SidebarSection::Sessions);
        let agent_rows = if agents_collapsed {
            0
        } else {
            self.agents.len().min(max_agents)
        };
        let show_detail =
            !compact && show_agents && !agents_collapsed && self.selected_run().is_some();
        let compact_density = self.settings_ui.prefs.is_compact();
        let agent_row_h = if compact_density { 38.0 } else { 46.0 };
        let search_h = if compact_density { 28.0 } else { NAV_ROW_H };
        let checklist_h = if self.checklist_hidden() {
            0.0
        } else {
            NAV_ROW_GAP + NAV_ROW_H
        };
        // New structure: search, checklist, Agents header and rows, divider, workspace list,
        // remote rows, Sessions header, spacer. The activity block is no longer drawn.
        let workspaces = self.workspace_section(height);
        // With no list to show the section still draws its header and a note (scanning or empty).
        let workspace_scanning = workspaces.is_none();
        let workspace_h = match &workspaces {
            Some(section) => section.height,
            None if workspace_scanning => WORKSPACE_HEADER_H + WORKSPACE_NOTE_H,
            None => 0.0,
        };
        // The workspace section is one block of the column (header, groups and notes inside).
        let workspace_children = usize::from(workspaces.is_some() || workspace_scanning);
        let remote_children = if self.remote_connected().is_empty() {
            0
        } else {
            2
        };
        let _ = (
            agent_rows,
            agent_row_h,
            show_agents,
            agents_collapsed,
            show_detail,
            compact,
        );
        // The Bots section: a header and one 24px row per bot plus the New bot row, 4px apart.
        let bot_rows = self.bots_sidebar_rows().len();
        let (bots_h, bots_children) = if bot_rows == 0 {
            (0.0, 0)
        } else {
            (SESSIONS_HEAD_H + (bot_rows + 1) as f32 * 28.0, 2)
        };
        let fixed_h =
            search_h + checklist_h + AGENTS_BLOCK_H + workspace_h + SESSIONS_HEAD_H + bots_h;
        // Search block, agents block, Sessions header and the trailing spacer.
        let mut base_children = 4 + remote_children + bots_children;
        base_children += workspace_children;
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
        let (session_slots, show_overflow) = if sessions_collapsed {
            (0, false)
        } else {
            session_slots_sized(
                self.filtered_sessions().len(),
                base_children,
                fixed_h,
                height,
                row_h,
                overflow_h,
            )
        };
        SidebarPlan {
            max_agents,
            max_activity: 0,
            show_agents,
            show_detail,
            show_activity: false,
            agents_collapsed,
            activity_collapsed: false,
            sessions_collapsed,
            session_slots,
            show_overflow,
        }
    }

    /// The plan for the sidebar as the view draws it: the view and the wheel clamp both read it,
    /// so the rows drawn and the rows the list can scroll over never disagree.
    pub fn current_sidebar_plan(&self) -> SidebarPlan {
        self.sidebar_plan(self.sidebar_height() - self.sidebar_footer_height())
    }

    /// Farthest the session list scrolls: sessions beyond the rows the sidebar can show.
    pub(super) fn max_sidebar_scroll(&self) -> usize {
        let plan = self.current_sidebar_plan();
        if plan.sessions_collapsed {
            return 0;
        }
        self.filtered_sessions()
            .len()
            .saturating_sub(plan.session_slots)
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
