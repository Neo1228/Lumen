//! The worktree list in the sidebar: a section header
//! with the list controls, repository groups that fold, and one card per worktree with a status
//! dot, branch, git facts and agent state. Pressing a card switches workspace.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{
    GroupBy, ViewFilter, WORKSPACE_GROUP_H, WORKSPACE_HEADER_H, WORKSPACE_NOTE_H, WORKSPACE_ROW_H,
    WorkspaceLine, WorkspaceRowView, WorkspaceSection,
};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::nav_icons;
use crate::view::shell::rail::clear_search_button;
use crate::view::text::{fit_text, fit_text_owned, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, FS_CAPTION, FS_SMALL, FS_TINY, RADIUS_LG, RADIUS_SM, cyan, dim, edges, fg_body,
    fg_text, green, muted, red, sidebar_surface, yellow,
};
use crate::view::widgets::{
    fixed_label, fixed_label_medium, fixed_label_semibold, ghost_svg_button, is_hovered,
    sized_label, spacer,
};
use lumen_framework::FontWeight;

/// Width of the status lane (dot) at the card's left edge.
const LANE_W: f32 = 12.0;

/// The whole section as sidebar children, in column order.
pub(in crate::view) fn workspaces_section(
    state: &State,
    section: &WorkspaceSection,
    width: f32,
) -> Vec<El> {
    let inner = width - 16.0;
    let mut out = Vec::with_capacity(3);
    out.push(section_header(
        state,
        section.view.group_by == GroupBy::Repo,
        section.view.sort.label(),
        inner,
    ));
    if section.filter_row {
        out.push(filter_row(state, section));
    }
    let mut list = col()
        .key("sidebar.workspaces")
        .role("list")
        .label(tr("shell.workspaces.title"))
        .gap(0.0);
    let mut list_h = 0.0_f32;
    let mut flat = 0usize;
    for line in &section.lines {
        match *line {
            WorkspaceLine::Group(gi) => {
                list_h += WORKSPACE_GROUP_H;
                if let Some(group) = section.view.groups.get(gi) {
                    list = list.child(group_header(state, gi, group, inner));
                }
            }
            WorkspaceLine::Row(gi, ri) => {
                list_h += WORKSPACE_ROW_H;
                let index = flat;
                flat += 1;
                if let Some(row_view) = section
                    .view
                    .groups
                    .get(gi)
                    .and_then(|group| group.rows.get(ri))
                {
                    list = list.child(workspace_card(state, index, row_view, inner));
                }
            }
        }
    }
    out.push(list.size(Size::Grow(1.0), Size::Fixed(list_h)));
    if section.view.total == 0 {
        out.push(empty_row(state, section, inner));
    } else if section.hidden > 0 {
        out.push(note_row(
            &tr_args(
                "shell.workspaces.more",
                &[("n", Arg::Usize(section.hidden))],
            ),
            "workspaces.more",
            Some(|s: &mut State| s.toggle_all_workspace_groups()),
        ));
    }
    out
}

fn empty_text(section: &WorkspaceSection) -> String {
    if section.view.scanning {
        return tr("board.scanning");
    }
    match section.view.view {
        ViewFilter::Active => tr("shell.workspaces.empty_active"),
        ViewFilter::Sleeping => tr("shell.workspaces.empty_sleeping"),
        ViewFilter::Archived => tr("shell.workspaces.empty_archived"),
    }
}

/// An empty-state row: the reason on the left and the action that resolves it on the right.
fn empty_row(state: &State, section: &WorkspaceSection, inner: f32) -> El {
    let searching = !state.input().search.trim().is_empty();
    let action_label = if searching {
        tr("shell.rail.clear_search")
    } else {
        tr("shell.workspaces.new")
    };
    let action_w = text_width_px(&action_label, FS_TINY, false) + 14.0;
    let text = fit_text(
        &empty_text(section),
        FS_CAPTION,
        (inner - 16.0 - action_w - 8.0).max(40.0),
        false,
    );
    let action = if searching {
        clear_search_button(state, "workspaces.clear_search")
    } else {
        sidebar_text_button(state, "workspaces.empty.new", &action_label, |s| {
            s.open_new_workspace();
        })
    };
    row()
        .key("workspaces.empty")
        .size(Size::Grow(1.0), Size::Fixed(WORKSPACE_NOTE_H))
        .padding(Edges::xy(8.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .child(fixed_label(&text, FS_CAPTION, muted(), 16.0))
        .child(spacer())
        .child(action)
}

/// A compact text action at the trailing edge of an empty-state row.
fn sidebar_text_button(state: &State, key: &str, label: &str, action: fn(&mut State)) -> El {
    let hovered = is_hovered(state, key);
    let label_w = (text_width_px(label, FS_TINY, false) + 1.0).ceil();
    row()
        .button(key, label.to_owned())
        .size(Size::Fixed(label_w + 12.0), Size::Fixed(24.0))
        .radius(RADIUS_SM)
        .fill(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .center()
        .on_press(move |s: &mut State| action(s))
        .child(fixed_label_medium(
            label,
            FS_TINY,
            if hovered { fg_text() } else { muted() },
            15.0,
        ))
}

/// Header and loading row while the first workspace scan runs; the list itself is still empty.
pub(in crate::view) fn workspaces_scanning(state: &State, width: f32) -> Vec<El> {
    let view = state.workspace_list_view();
    vec![
        section_header(
            state,
            view.group_by == GroupBy::Repo,
            view.sort.label(),
            width - 16.0,
        ),
        row()
            .key("workspaces.scanning")
            .role("status")
            .label(tr("board.scanning"))
            .size(Size::Grow(1.0), Size::Fixed(WORKSPACE_NOTE_H))
            .padding(Edges::xy(8.0, 0.0))
            .gap(6.0)
            .align(Align::Center)
            .child(El::icon(icons::svg(AppIcon::Refresh), 12.0, muted()))
            .child(fixed_label(
                &fit_text(
                    &tr("board.scanning"),
                    FS_CAPTION,
                    (width - 44.0).max(40.0),
                    false,
                ),
                FS_CAPTION,
                muted(),
                16.0,
            )),
    ]
}

fn note_row(text: &str, key: &str, action: Option<fn(&mut State)>) -> El {
    let mut note = row()
        .key(key)
        .size(Size::Grow(1.0), Size::Fixed(WORKSPACE_NOTE_H))
        .padding(Edges::xy(8.0, 0.0))
        .align(Align::Center)
        .radius(RADIUS_SM)
        .child(fixed_label(text, FS_CAPTION, muted(), 16.0));
    if let Some(action) = action {
        note = note
            .role("button")
            .label(text.to_owned())
            .focusable(true)
            .on_press(move |s: &mut State| action(s));
    }
    note
}

/// `SidebarSectionHeader`: the same 36px band as the other sections (title, then controls).
/// Controls drop from the lowest priority up so the title and New workspace always fit.
fn section_header(state: &State, grouped: bool, sort_label: &str, width: f32) -> El {
    let title_color = crate::theme_tokens::mix(muted(), sidebar_surface(), 80.0);
    let title = tr("shell.workspaces.title");
    let title_w = text_width_px(&title, FS_SMALL, true) + 1.0;
    // Padding 8+4, then one 4px gap per boundary, 24px per control.
    let action_budget = (width - 12.0 - title_w - 4.0).max(0.0);
    let max_actions = ((action_budget / 28.0).floor() as usize).clamp(1, 5);
    let group_label = if grouped {
        tr("shell.workspaces.show_flat")
    } else {
        tr("shell.workspaces.group_repo")
    };
    let mut header = row()
        .key("section.workspaces")
        .heading(2)
        .label(title.clone())
        .size(Size::Grow(1.0), Size::Fixed(WORKSPACE_HEADER_H))
        .padding(edges(8.0, 4.0, 4.0, 0.0))
        .align(Align::Center)
        .gap(4.0)
        .child(fixed_label_semibold(&title, FS_SMALL, title_color, 16.0))
        .child(spacer());
    if max_actions >= 3 {
        header = header.child(ghost_svg_button(
            state,
            if grouped {
                nav_icons::FOLDER_TREE
            } else {
                nav_icons::LIST
            },
            "workspaces.group",
            &group_label,
            14.0,
            grouped,
            |s| s.toggle_workspace_group_by(),
        ));
    }
    if max_actions >= 2 {
        header = header.child(ghost_svg_button(
            state,
            nav_icons::ARROW_UP_DOWN,
            "workspaces.sort",
            sort_label,
            14.0,
            false,
            |s| s.cycle_workspace_sort(),
        ));
    }
    if max_actions >= 4 {
        header = header.child(ghost_svg_button(
            state,
            nav_icons::BOARD,
            "workspaces.board",
            tr("shell.workspaces.board"),
            14.0,
            false,
            |s| s.open_board(),
        ));
    }
    if max_actions >= 5 {
        header = header.child(ghost_svg_button(
            state,
            nav_icons::BRUSH_CLEANING,
            "workspaces.cleanup",
            tr("shell.workspaces.cleanup"),
            14.0,
            false,
            |s| s.open_cleanup(),
        ));
    }
    header.child(ghost_svg_button(
        state,
        icons::svg(AppIcon::Plus),
        "workspaces.new",
        tr("shell.workspaces.new"),
        14.0,
        false,
        |s| s.open_new_workspace(),
    ))
}

/// Active / Sleeping / Archived chips with the counts the other views hold.
fn filter_row(state: &State, section: &WorkspaceSection) -> El {
    let view = &section.view;
    let chips = [
        (
            ViewFilter::Active,
            tr("shell.workspaces.filter_active"),
            "workspaces.view.active",
            tr("shell.workspaces.show_active"),
            0usize,
        ),
        (
            ViewFilter::Sleeping,
            tr("shell.workspaces.filter_sleeping"),
            "workspaces.view.sleeping",
            tr("shell.workspaces.show_sleeping"),
            view.sleeping,
        ),
        (
            ViewFilter::Archived,
            tr("shell.workspaces.filter_archived"),
            "workspaces.view.archived",
            tr("shell.workspaces.show_archived"),
            view.archived,
        ),
    ];
    let mut line = row()
        .key("workspaces.filters")
        .size(Size::Grow(1.0), Size::Fixed(WORKSPACE_NOTE_H))
        .padding(Edges::xy(8.0, 0.0))
        .gap(4.0)
        .align(Align::Center);
    for (filter, name, key, aria, count) in chips {
        let text = if count > 0 {
            format!("{name} {count}")
        } else {
            name.clone()
        };
        let selected = view.view == filter;
        let hovered = is_hovered(state, key);
        let text_w = text_width_px(&text, FS_TINY, false).ceil();
        line = line.child(
            row()
                .button(key, &aria)
                .checked(selected)
                .size(Size::Fixed(text_w + 12.0), Size::Fixed(20.0))
                .radius(RADIUS_SM)
                .fill(if selected {
                    fg_u8(23)
                } else if hovered {
                    fg_u8(ALPHA_HOVER)
                } else {
                    Color::TRANSPARENT
                })
                .center()
                .on_press(move |s: &mut State| s.set_workspace_view(filter))
                .child(
                    El::text(text, FS_TINY, if selected { fg_text() } else { muted() })
                        .size(Size::Fixed(text_w + 1.0), Size::Fixed(15.0)),
                ),
        );
    }
    line
}

/// A repository header: fold chevron, name, row count. Pressing folds the group.
fn group_header(
    state: &State,
    index: usize,
    group: &crate::state::WorkspaceGroupView,
    inner: f32,
) -> El {
    let key = format!("workspaces.repo.{index}");
    let hovered = is_hovered(state, &key);
    let count = group.total.to_string();
    let name = fit_text(
        &group.name,
        FS_SMALL,
        inner - 16.0 - 12.0 - 8.0 - text_width_px(&count, FS_TINY, false) - 8.0,
        true,
    );
    let root = group.root.clone();
    row()
        .button(key, {
            let action = if group.collapsed {
                tr("shell.workspaces.expand")
            } else {
                tr("shell.workspaces.collapse")
            };
            tr_args(
                "shell.workspaces.group_aria",
                &[
                    ("action", Arg::Str(&action)),
                    ("name", Arg::Str(&group.name)),
                    ("n", Arg::Usize(group.total)),
                ],
            )
        })
        .access(lumen_framework::AccessInfo::default().with_expanded(!group.collapsed))
        .size(Size::Grow(1.0), Size::Fixed(WORKSPACE_GROUP_H))
        .radius(RADIUS_SM)
        .padding(Edges::xy(8.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .fill(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .on_press(move |s: &mut State| s.toggle_workspace_group(&root))
        .child(El::icon(
            icons::svg(if group.collapsed {
                AppIcon::ChevronRight
            } else {
                AppIcon::ChevronDown
            }),
            12.0,
            muted(),
        ))
        .child(fixed_label_semibold(&name, FS_SMALL, fg_text(), 16.0))
        .child(spacer())
        .child(fixed_label(&count, FS_TINY, dim(), 15.0))
}

/// Dot colour of a card: agent work first, then the checkpoint status, then git state.
fn status_color(row_view: &WorkspaceRowView) -> Color {
    if row_view.agents > 0 || row_view.busy {
        return cyan();
    }
    match row_view.status.as_str() {
        "completed" | "done" => green(),
        "in-progress" | "doing" => yellow(),
        "in-review" => cyan(),
        _ if row_view.dirty > 0 => yellow(),
        _ => dim(),
    }
}

fn agent_label(row_view: &WorkspaceRowView) -> Option<String> {
    if row_view.agents > 0 {
        Some(tr_args(
            "shell.workspaces.agents_running",
            &[("n", Arg::Usize(row_view.agents))],
        ))
    } else if row_view.busy {
        Some(tr("shell.workspaces.agent_working"))
    } else {
        None
    }
}

/// The git facts on a card's right edge: uncommitted count and ahead/behind.
fn trailing_facts(row_view: &WorkspaceRowView) -> [Option<(String, Color)>; 3] {
    let mut facts: [Option<(String, Color)>; 3] = [None, None, None];
    let mut at = 0;
    if row_view.dirty > 0 {
        facts[at] = Some((format!("●{}", row_view.dirty), yellow()));
        at += 1;
    }
    if row_view.ahead > 0 {
        facts[at] = Some((format!("↑{}", row_view.ahead), muted()));
        at += 1;
    }
    if row_view.behind > 0 {
        facts[at] = Some((format!("↓{}", row_view.behind), muted()));
    }
    facts
}

fn card_fill(active: bool, hovered: bool) -> Color {
    // Same washes as the session rows (`main.css` v2 card).
    let dark = t().dark;
    if active {
        fg_u8(if dark { 23 } else { 19 })
    } else if hovered {
        fg_u8(if dark { 14 } else { 11 })
    } else {
        Color::TRANSPARENT
    }
}

/// Width of the pull-request badge on a card: icon, gap and label.
fn pr_badge_width(label: Option<&str>) -> f32 {
    label.map_or(0.0, |label| {
        12.0 + 4.0 + text_width_px(label, FS_TINY, false) + 1.0
    })
}

/// A small `#42` badge on the card's trailing edge; hidden when the forge cache has no open PR.
fn pr_badge(pr: &crate::state::WorkspacePr, label: &str) -> El {
    let color = match pr.state.as_str() {
        "draft" => muted(),
        "merged" => cyan(),
        "closed" => dim(),
        _ => green(),
    };
    row()
        .size(
            Size::Fixed(12.0 + 4.0 + text_width_px(label, FS_TINY, false) + 1.0),
            Size::Fixed(16.0),
        )
        .gap(4.0)
        .align(Align::Center)
        .child(El::icon(icons::svg(AppIcon::GitBranch), 12.0, color))
        .child(fixed_label(label, FS_TINY, color, 15.0))
}

/// One worktree card (46px): status dot, name over branch, PR badge, git facts. Actions live on
/// the row's context menu, not hover-only buttons.
fn workspace_card(state: &State, index: usize, row_view: &WorkspaceRowView, inner: f32) -> El {
    let open_key = format!("ws.open.{index}");
    let hovered = is_hovered(state, &open_key);
    let mut facts = trailing_facts(row_view);
    let pr_label = row_view.pr.as_ref().map(crate::state::WorkspacePr::label);
    // Keep the workspace name readable at the narrowest sidebar before showing secondary badges.
    // Padding 8+8, lane and gap; the remaining space is split between text and trailing badges.
    let content = inner - 16.0 - LANE_W - 8.0;
    let min_text = 112.0_f32.min((content - 8.0).max(60.0));
    let mut trailing_budget = (content - min_text).max(0.0);
    let mut trailing_w = 0.0_f32;
    let mut trailing_count = 0.0_f32;
    let mut show_pr = false;
    if let Some(label) = pr_label.as_deref() {
        let width = pr_badge_width(Some(label));
        if width + 8.0 <= trailing_budget {
            show_pr = true;
            trailing_w += width;
            trailing_count += 1.0;
            trailing_budget -= width + 8.0;
        }
    }
    let mut keep_facts = true;
    for fact in &mut facts {
        let Some((text, _)) = fact else { continue };
        let width = text_width_px(text, FS_TINY, false) + 1.0;
        if keep_facts && width + 8.0 <= trailing_budget {
            trailing_w += width;
            trailing_count += 1.0;
            trailing_budget -= width + 8.0;
        } else {
            keep_facts = false;
            *fact = None;
        }
    }
    let text_budget = (content - trailing_w - trailing_count * 8.0).max(40.0);
    let title = fit_text(&row_view.name, 13.0, text_budget, row_view.active);
    let mut subtitle = if row_view.branch.is_empty() {
        tr("shell.workspaces.detached")
    } else {
        row_view.branch.clone()
    };
    if row_view.missing {
        subtitle = tr("shell.workspaces.missing");
    }
    let agent = agent_label(row_view);
    if let Some(label) = &agent {
        subtitle.push_str(" · ");
        subtitle.push_str(label);
    }
    let subtitle = fit_text_owned(subtitle, FS_CAPTION, text_budget, false);
    let dim_row = row_view.sleeping || row_view.archived;
    let title_color = if dim_row {
        muted()
    } else if row_view.active {
        fg_text()
    } else {
        fg_body()
    };
    let sub_color = if agent.is_some() && !dim_row {
        cyan()
    } else {
        muted()
    };
    let lane = if row_view.missing || row_view.locked {
        El::icon(
            nav_icons::CIRCLE_ALERT,
            12.0,
            if row_view.missing { red() } else { muted() },
        )
    } else if row_view.sleeping {
        El::icon(nav_icons::MOON, 11.0, muted())
    } else {
        row()
            .size(Size::Fixed(8.0), Size::Fixed(8.0))
            .radius(4.0)
            .fill(status_color(row_view))
    };
    let lane = row()
        .size(Size::Fixed(LANE_W), Size::Fixed(16.0))
        .center()
        .child(lane);
    let path = row_view.path.clone();
    let pr_aria = row_view
        .pr
        .as_ref()
        .map(|pr| {
            tr_args(
                "shell.workspaces.pr_aria",
                &[
                    ("label", Arg::Str(pr_label.as_deref().unwrap_or_default())),
                    ("state", Arg::Str(&pr.state)),
                ],
            )
        })
        .unwrap_or_default();
    let branch_label = if row_view.branch.is_empty() {
        tr("shell.workspaces.detached")
    } else {
        row_view.branch.clone()
    };
    let current = if row_view.active {
        tr("shell.workspaces.current")
    } else {
        String::new()
    };
    let label = tr_args(
        "shell.workspaces.card_aria",
        &[
            ("name", Arg::Str(&row_view.name)),
            ("branch", Arg::Str(&branch_label)),
            ("current", Arg::Str(&current)),
            ("pr", Arg::Str(&pr_aria)),
        ],
    );
    let mut main = row()
        .button(open_key, label)
        .role("listitem")
        .checked(row_view.active)
        .size(Size::Grow(1.0), Size::Grow(1.0))
        .padding(edges(8.0, 0.0, 8.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .on_press(move |s: &mut State| s.open_workspace_row(&path))
        .child(lane)
        .child(
            col()
                .size(Size::Grow(1.0), Size::Fixed(36.0))
                .gap(2.0)
                .child(sized_label(
                    title,
                    13.0,
                    title_color,
                    18.0,
                    if row_view.active {
                        FontWeight::Medium
                    } else {
                        FontWeight::Regular
                    },
                    row_view.active,
                ))
                .child(fixed_label(&subtitle, FS_CAPTION, sub_color, 15.0)),
        );
    if show_pr && let Some(pr) = &row_view.pr {
        main = main.child(pr_badge(pr, pr_label.as_deref().unwrap_or_default()));
    }
    for (text, color) in facts.iter().flatten() {
        main = main.child(fixed_label(text, FS_TINY, *color, 15.0));
    }
    row()
        .key(format!("ws.card.{index}"))
        .size(Size::Grow(1.0), Size::Fixed(WORKSPACE_ROW_H))
        .radius(RADIUS_LG)
        .fill(card_fill(row_view.active, hovered))
        .align(Align::Center)
        .child(main)
}
