//! The sidebar column: agents, recent activity and the session list, sized by the sidebar plan.

use crate::state::SidebarPlan;
use crate::view::prelude::*;
use crate::view::shell::agents::{activity_row, agent_card, agent_detail, agent_row, recent_tools};
use crate::view::shell::rail::{session_row, sidebar_search_row, workspace_checkpoint_row};
use crate::view::shell::workspaces::workspaces_section;
use crate::view::text::fit_text;
use crate::view::theme::{FS_CAPTION, FS_LABEL, edges, muted, sidebar_surface};
use crate::view::widgets::{fixed_label_medium, section_header, spacer};

pub(in crate::view) fn sidebar(state: &State, width: f32, height: f32) -> El {
    let mut side = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(sidebar_surface())
        .padding(edges(8.0, 8.0, 8.0, 8.0))
        .gap(4.0)
        .clip()
        .child(sidebar_search_row(state, width));

    side = side.child(agent_card(state, width));
    if let Some(meta) = state
        .active_workspace_meta()
        .filter(|meta| !meta.comment.is_empty() || !meta.status.is_empty())
    {
        side = side.child(workspace_checkpoint_row(meta, width));
    }
    if let Some(section) = state.workspace_section(height) {
        side = side.children(workspaces_section(state, &section, width));
    }
    let tools = recent_tools(state);
    let filtered = state.filtered_sessions();
    let plan = state.sidebar_plan(height);
    side = side.children(agents_section(state, width, &plan));
    if plan.show_activity {
        let activity_right = format!("{} recent", tools.len().min(plan.max_activity));
        side = side.child(section_header("Activity", &activity_right));
        for tool in tools.iter().take(plan.max_activity) {
            side = side.child(activity_row(tool, width));
        }
    }
    side = side.children(sessions_section(state, width, &filtered, &plan));
    // The sidebar footer hides while the app rail is on; the rail
    // already carries Settings and the tab strip carries New session.
    side.child(spacer())
}

/// A `list` that parents the `listitem` rows below a section header. It lays out exactly like the
/// rows would directly in the sidebar column (same 4px gap, full width, content height).
fn list_box(key: &str, label: &str) -> El {
    col()
        .key(key)
        .role("list")
        .label(label)
        .size(Size::Grow(1.0), Size::Auto)
        .gap(4.0)
}

/// `scrollable_page` and the sidebar plan measure direct children, so the list wrapper carries the
/// exact height of its rows plus the 4px gap it applies between them.
fn fixed_list(mut list: El) -> El {
    let mut height = 0.0;
    for (index, child) in list.children.iter().enumerate() {
        if let Size::Fixed(h) = child.style.height {
            height += h;
            if index > 0 {
                height += 4.0;
            }
        }
    }
    list.style.height = Size::Fixed(height);
    list
}

fn agents_section(state: &State, width: f32, plan: &SidebarPlan) -> Vec<El> {
    let mut out = Vec::new();
    if plan.show_agents {
        let active_agents = state.active_agents();
        let agents_right = format!("{active_agents} active · {} total", state.agents().len());
        out.push(section_header("Agents", &agents_right));
        let mut list = list_box("sidebar.agents", "Agents");
        for run in state.agents().iter().rev().take(plan.max_agents) {
            let selected = state.selected_agent() == Some(run.id);
            list = list.child(agent_row(state, run, selected, width));
        }
        out.push(fixed_list(list));
        if plan.show_detail
            && let Some(run) = state.selected_run()
        {
            out.push(agent_detail(run, width));
        }
    }
    out
}

fn sessions_section(state: &State, width: f32, filtered: &[usize], plan: &SidebarPlan) -> Vec<El> {
    let session_slots = plan.session_slots;
    // A filtered list counts what matches: `k of N`.
    let sessions_right = if filtered.len() == state.sessions().len() {
        format!("{} total", state.sessions().len())
    } else {
        format!("{} of {}", filtered.len(), state.sessions().len())
    };
    let mut out = vec![section_header("Sessions", &sessions_right)];
    if filtered.is_empty() {
        out.push(
            row()
                .size(Size::Grow(1.0), Size::Fixed(38.0))
                .padding(Edges::xy(8.0, 6.0))
                .align(Align::Center)
                .child(
                    El::text("No sessions match", FS_LABEL, muted())
                        .fit_content()
                        .height(Size::Fixed(18.0)),
                ),
        );
        return out;
    }
    let max_offset = filtered.len().saturating_sub(session_slots);
    let offset = state.scroll().sidebar_scroll.min(max_offset);
    let mut list = list_box("sidebar.sessions", "Sessions");
    for index in filtered.iter().copied().skip(offset).take(session_slots) {
        if let Some(session) = state.sessions().get(index) {
            list = list.child(session_row(state, index, session, width));
        }
    }
    out.push(fixed_list(list));
    if plan.show_overflow || offset > 0 {
        let above = offset;
        let below = filtered.len().saturating_sub(offset + session_slots);
        let label = match (above, below) {
            (0, below) => format!("{below} more below · scroll"),
            (above, 0) => format!("{above} more above · scroll"),
            (above, below) => format!("{above} above · {below} below · scroll"),
        };
        let label = fit_text(&label, FS_CAPTION, (width - 32.0).max(60.0), false);
        out.push(
            row()
                .button("sessions.more", label.clone())
                .size(Size::Grow(1.0), Size::Fixed(28.0))
                .radius(crate::view::theme::RADIUS_SM)
                .padding(Edges::xy(8.0, 0.0))
                .align(Align::Center)
                .on_press(move |s: &mut State| {
                    s.page_sessions(session_slots, max_offset);
                })
                .child(fixed_label_medium(&label, FS_CAPTION, muted(), 16.0)),
        );
    }
    out
}
