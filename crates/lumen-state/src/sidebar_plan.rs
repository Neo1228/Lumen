//! What the sidebar shows at a given height; shared by the view (rendering) and the wheel clamp.

use lumen_core::layout::{self, session_slots_sized};

use crate::State;
use crate::workspaces::{SidebarSection, WORKSPACE_GROUP_H, WORKSPACE_HEADER_H, WORKSPACE_NOTE_H};

/// The tallest workspace card with its gap: the one the Bots list always leaves room for.
const WORKSPACE_CARD_MAX_H: f32 = 64.0;
/// The column's 4px gaps between its blocks.
const COLUMN_GAPS_H: f32 = 32.0;

/// Height of the Bots header row.
pub const BOTS_HEAD_H: f32 = 32.0;
/// Height of one bot row and of one conversation nested under it, 4px apart.
pub const BOT_ROW_H: f32 = 48.0;
pub const BOT_CHAT_H: f32 = 24.0;
pub const BOT_GAP: f32 = 4.0;
/// Height of the search field the Bots header opens.
const BOTS_SEARCH_H: f32 = 32.0;
/// The rule under the Bots section, with its margins.
pub const BOTS_RULE_H: f32 = 9.0;
/// Height of the "no match" row of a filtered list.
const BOTS_NOTE_H: f32 = 48.0;
/// Height of the Sessions header band: 4px and the 32px header.
const SESSIONS_HEAD_H: f32 = 36.0;
/// One task row of the Tasks section.
pub const TASK_SIDEBAR_ROW_H: f32 = 28.0;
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
        let mut extras = slots.saturating_sub(5);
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

    fn has_sidebar_bots(&self) -> bool {
        self.bots_enabled() && !self.bots_list().is_empty()
    }

    fn sidebar_top_h(&self) -> f32 {
        let search_h = if self.app.settings_ui.prefs.is_compact() {
            28.0
        } else {
            NAV_ROW_H
        };
        let checklist_h = if self.checklist_hidden() {
            0.0
        } else {
            NAV_ROW_GAP + NAV_ROW_H
        };
        search_h + checklist_h
    }

    fn bots_chrome_h(&self) -> f32 {
        let searching = self.bots_sidebar_search_open() && !self.bots_collapsed();
        BOTS_HEAD_H + BOTS_RULE_H + if searching { BOTS_SEARCH_H } else { 0.0 }
    }

    /// `(content, viewport)` heights of the bot list in a sidebar `height` tall. The list takes
    /// what the rows need, but leaves room for a project row and a session row under it.
    #[must_use]
    pub fn bots_list_geometry(&self, height: f32) -> (f32, f32) {
        if !self.has_sidebar_bots() || self.bots_collapsed() {
            return (0.0, 0.0);
        }
        let rows = self.bots_sidebar_visible_rows();
        let content = if rows.is_empty() {
            BOTS_NOTE_H
        } else {
            let mut content = 0.0;
            for bot in &rows {
                content += BOT_ROW_H + BOT_GAP;
                if self.bots_chats_open(&bot.id) {
                    content += bot.chats.len() as f32 * (BOT_CHAT_H + BOT_GAP) + BOT_GAP;
                }
            }
            content - BOT_GAP
        };
        let below = WORKSPACE_HEADER_H
            + WORKSPACE_GROUP_H
            + WORKSPACE_CARD_MAX_H
            + WORKSPACE_NOTE_H
            + SESSIONS_HEAD_H
            + layout::SIDEBAR_SESSION_ROW_H;
        let room = height - self.sidebar_top_h() - self.bots_chrome_h() - below - COLUMN_GAPS_H;
        (content, content.min(room.max(2.0 * BOT_ROW_H)))
    }

    /// Height the Bots section takes above Projects.
    fn bots_section_h(&self, height: f32) -> f32 {
        if !self.has_sidebar_bots() {
            0.0
        } else {
            self.bots_chrome_h() + self.bots_list_geometry(height).1
        }
    }

    /// Height of the Tasks section: its header and one row per task shown.
    fn task_section_h(&self) -> f32 {
        let rows = self.task_sidebar_rows().len();
        if rows == 0 {
            0.0
        } else {
            SESSIONS_HEAD_H + TASK_SIDEBAR_ROW_H * rows as f32 + 4.0 * (rows - 1) as f32
        }
    }

    /// Room the workspace rows may fill once the Bots section has taken its share.
    pub(crate) fn workspace_room(&self, height: f32) -> f32 {
        let bots = self.bots_section_h(height);
        if bots == 0.0 {
            return f32::MAX;
        }
        let other = self.sidebar_top_h()
            + bots
            + self.task_section_h()
            + WORKSPACE_HEADER_H
            + WORKSPACE_NOTE_H
            + SESSIONS_HEAD_H
            + layout::SIDEBAR_SESSION_ROW_H
            + COLUMN_GAPS_H;
        (height - other).max(WORKSPACE_CARD_MAX_H + WORKSPACE_GROUP_H)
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
        let show_agents = !self.fleet.agents.is_empty();
        let agents_collapsed =
            show_agents && self.sidebar_section_collapsed(SidebarSection::Agents);
        let sessions_collapsed = self.sidebar_section_collapsed(SidebarSection::Sessions);
        let show_detail =
            !compact && show_agents && !agents_collapsed && self.selected_run().is_some();
        let compact_density = self.app.settings_ui.prefs.is_compact();
        // Search, checklist, Bots, divider, workspace list, remote rows, Sessions header, spacer.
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
        let remote = self.remote_sidebar_rows();
        // Header and list; the list's rows are 4px apart.
        let remote_h = if remote.is_empty() {
            0.0
        } else {
            SESSIONS_HEAD_H
                + remote
                    .iter()
                    .map(crate::RemoteSidebarRow::height)
                    .sum::<f32>()
                + 4.0 * (remote.len() - 1) as f32
        };
        let remote_children = if remote.is_empty() { 0 } else { 2 };
        let bots_h = self.bots_section_h(height);
        let bots_children = if bots_h > 0.0 { 3 } else { 0 };
        let task_h = self.task_section_h();
        let task_children = if task_h > 0.0 { 2 } else { 0 };
        let fixed_h =
            self.sidebar_top_h() + workspace_h + SESSIONS_HEAD_H + bots_h + remote_h + task_h;
        // Search block, Sessions header and the trailing spacer.
        let base_children =
            3 + remote_children + bots_children + workspace_children + task_children;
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
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-sidebar", "plan");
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
