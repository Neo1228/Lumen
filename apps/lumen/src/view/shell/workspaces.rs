//! The worktree list in the sidebar: a section header with the list controls, repository groups
//! that fold, and one card per worktree. A card is a title row (name, then the time since the
//! last activity, a spinner while an agent works, or the "Needs you" pill) and, when agents run
//! there, a second row with one glyph and status dot per agent and the pull-request icon.
//! Pressing a card switches workspace.

use crate::icons::{self, AppIcon};
use crate::state::{
    AgentMark, AgentMarkState, GroupBy, ViewFilter, WORKSPACE_CARD_GAP, WORKSPACE_GROUP_H,
    WORKSPACE_NOTE_H, WorkspaceLine, WorkspaceRowView, WorkspaceSection,
};
use crate::theme_tokens::SPACE_XS;
use crate::theme_tokens::fg_u8;
use crate::view::brand as rt;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::agent_glyphs;
use crate::view::shell::nav_icons;
use crate::view::shell::rail::clear_search_button;
use crate::view::shell::sidebar::{SIDEBAR_INSET, section_action, section_head};
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::ICON_MD;
use crate::view::theme::{ALPHA_HOVER, FS_CAPTION, FS_BODY, FS_SMALL, RADIUS_MD, RADIUS_SM, edges, fg_text, muted, red, sidebar_surface, wash, yellow};
use crate::view::theme::{ALPHA_TINT, RADIUS_XS};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{fixed_label, is_hovered, sized_label, spacer, workspace_reveal_glow};
use lumen_framework::FontWeight;
use lumen_i18n::Arg;

mod card;
mod filter;
mod headers;
use card::workspace_card;
pub(super) use card::{elapsed_label, mark_dot, mark_state_label, overlap_text};
use filter::filter_row;
pub(in crate::view) use headers::workspaces_scanning;
use headers::{empty_row, group_header, note_row, section_header};
use crate::view::theme::{SPACE_SM};
use crate::view::theme::{CONTROL, CONTROL_INNER};
use crate::view::theme::LINE_H_SMALL;

/// Height of the title row of a card and the hit height of a group header.
const TITLE_ROW_H: f32 = CONTROL_INNER;
/// The Run / Stop button of a card whose repository has a run script.
const RUN_BUTTON_W: f32 = 20.0;
/// Height of a group header row inside its slot.
const GROUP_ROW_H: f32 = CONTROL;
/// Width the elapsed time is right-aligned in: 2.5em at 10px.
const TIME_W: f32 = 25.0;
/// Height of the time label's box (the 10px text has no extra leading).
const TIME_H: f32 = LINE_H_SMALL;
/// Space between the cluster at the right of a row and the card's inner edge.
const CLUSTER_PAD: f32 = SPACE_SM;

/// The whole section as sidebar children, in column order: one block, padded by the inset, that
/// holds the header, the repository groups and cards, and the trailing note row.
pub(in crate::view) fn workspaces_section(
    state: &State,
    section: &WorkspaceSection,
    width: f32,
) -> Vec<El> {
    let inner = width - SIDEBAR_INSET * 2.0;
    let mut block = col()
        .key("sidebar.projects")
        .size(Size::Grow(1.0), Size::Fixed(section.height))
        .padding(edges(SIDEBAR_INSET, SPACE_XS, SIDEBAR_INSET, 0.0))
        .child(section_header(
            state,
            section.view.group_by != GroupBy::None,
            &lumen_i18n::tr_source(section.view.sort.label()),
            inner,
            true,
        ))
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)));
    if state.sidebar_section_collapsed(crate::state::SidebarSection::Projects) {
        return vec![block];
    }
    if section.filter_row {
        block = block.child(filter_row(state, section));
    }
    let mut list = col()
        .key("sidebar.workspaces")
        .enter(crate::view::widgets::enter::sidebar_fold(
            "sidebar.workspaces",
            0.0,
        ))
        .role("list")
        .label(tr("shell.workspaces.title"))
        .access(lumen_framework::AccessInfo::default().with_wheel_scroll())
        .gap(0.0);
    let mut list_h = 0.0_f32;
    // Card keys carry the row's place in the whole list, so a scrolled list keeps them stable.
    let group_starts: Vec<usize> = section
        .view
        .groups
        .iter()
        .scan(0usize, |start, group| {
            let at = *start;
            *start += group.rows.len();
            Some(at)
        })
        .collect();
    let (dragged_path, over_path) = state.workspace_drag_paths();
    for line in &section.lines {
        match *line {
            WorkspaceLine::Group(gi) => {
                list_h += WORKSPACE_GROUP_H;
                if let Some(group) = section.view.groups.get(gi) {
                    list = list.child(group_header(state, gi, group, inner));
                }
            }
            WorkspaceLine::Row(gi, ri) => {
                let index = group_starts.get(gi).copied().unwrap_or(0) + ri;
                if let Some(row_view) = section
                    .view
                    .groups
                    .get(gi)
                    .and_then(|group| group.rows.get(ri))
                {
                    list_h += crate::state::row_height(row_view);
                    let dragging = dragged_path == Some(row_view.path.as_str());
                    let drop_target = over_path == Some(row_view.path.as_str());
                    list = list.child(workspace_card(
                        state,
                        index,
                        row_view,
                        inner,
                        dragging,
                        drop_target,
                    ));
                }
            }
        }
    }
    block = block.child(list.size(Size::Grow(1.0), Size::Fixed(list_h)));
    if section.view.total == 0 {
        block = block.child(empty_row(state, section, inner));
    } else if section.hidden > 0 || section.above > 0 {
        let note = if section.hidden > 0 {
            tr_args(
                "shell.workspaces.more",
                &[("n", Arg::Usize(section.hidden))],
            )
        } else {
            tr("sidebar_home.workspaces.back_to_top")
        };
        block = block.child(note_row(
            state,
            &note,
            "workspaces.more",
            inner,
            Some(|s: &mut State| s.page_workspaces()),
        ));
    }
    vec![block]
}
