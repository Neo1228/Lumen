//! The worktree list in the sidebar: a section header with the list controls, repository groups
//! that fold, and one card per worktree. A card is a title row (name, then the time since the
//! last activity, a spinner while an agent works, or the "Needs you" pill) and, when agents run
//! there, a second row with one glyph and status dot per agent and the pull-request icon.
//! Pressing a card switches workspace.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{
    AgentMark, AgentMarkState, GroupBy, ViewFilter, WORKSPACE_CARD_GAP, WORKSPACE_GROUP_H,
    WORKSPACE_NOTE_H, WorkspaceLine, WorkspaceRowView, WorkspaceSection,
};
use crate::theme_tokens::fg_u8;
use crate::view::brand as rt;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::agent_glyphs;
use crate::view::shell::nav_icons;
use crate::view::shell::rail::clear_search_button;
use crate::view::shell::sidebar::{SIDEBAR_INSET, section_action, section_head};
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    ALPHA_HOVER, FS_3XS, FS_BODY, FS_CAPTION, FS_TINY, RADIUS_LG, RADIUS_SM, edges, fg_text, muted,
    red, sidebar_surface, wash, yellow,
};
use crate::view::theme::{ALPHA_TINT, RADIUS_CHIP, RADIUS_XS};
use crate::view::theme::{ICON_MD, ICON_SM};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{
    fixed_label, fixed_label_medium, is_hovered, sized_label, spacer, workspace_reveal_glow,
};
use lumen_framework::FontWeight;

/// Height of the title row of a card and the hit height of a group header.
const TITLE_ROW_H: f32 = 20.0;
/// The Run / Stop button of a card whose repository has a run script.
const RUN_BUTTON_W: f32 = 20.0;
/// Height of a group header row inside its slot.
const GROUP_ROW_H: f32 = 28.0;
/// Width the elapsed time is right-aligned in (`min-w-[2.5em]` at 10px).
const TIME_W: f32 = 25.0;
/// Height of the time label's box (the 10px text has no extra leading).
const TIME_H: f32 = 14.0;
/// Space between the cluster at the right of a row and the card's inner edge.
const CLUSTER_PAD: f32 = 6.0;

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
        .padding(edges(SIDEBAR_INSET, 4.0, SIDEBAR_INSET, 0.0))
        .child(section_header(
            state,
            section.view.group_by != GroupBy::None,
            &crate::state::i18n::tr_source(section.view.sort.label()),
            inner,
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
    let filtered = !searching && section.view.view != ViewFilter::Active;
    // Nothing was ever added: say that, and offer the one action that fixes it.
    let none_added = !searching && !filtered && !section.view.scanning && !state.has_projects();
    let action_label = if searching {
        tr("shell.rail.clear_search")
    } else if filtered {
        tr("sidebar_home.workspaces.clear_filters")
    } else if none_added {
        tr("sidebar_home.workspaces.add")
    } else {
        tr("shell.workspaces.new")
    };
    let action_w = text_width_px(&action_label, FS_TINY, false) + 14.0;
    let said = if none_added {
        tr("sidebar_home.workspaces.no_projects")
    } else {
        empty_text(section)
    };
    // Two lines beside the action, which is the room the row already has.
    let text_w = (inner - 16.0 - action_w - 8.0).max(40.0);
    let mut lines = crate::view::text::wrap_to_width(&said, FS_CAPTION, text_w, false);
    if lines.len() > 2 {
        let rest = lines.split_off(1).join(" ");
        lines.push(fit_text(&rest, FS_CAPTION, text_w, false));
    }
    let words = lines.iter().fold(
        col().size(
            Size::Fixed(text_w),
            Size::Fixed(16.0 * lines.len().max(1) as f32),
        ),
        |words, line| words.child(fixed_label(line, FS_CAPTION, muted(), 16.0)),
    );
    let action = if searching {
        clear_search_button(state, "workspaces.clear_search")
    } else if filtered {
        sidebar_text_button(
            state,
            "workspaces.empty.clear_filters",
            &action_label,
            |s| {
                s.set_workspace_view(ViewFilter::Active);
            },
        )
    } else if none_added {
        sidebar_text_button(state, "workspaces.empty.add", &action_label, |s| {
            s.open_add_repo();
        })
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
        .child(words)
        .child(spacer())
        .child(action)
}

/// A compact text action at the trailing edge of an empty-state row.
fn sidebar_text_button(state: &State, key: &str, label: &str, action: fn(&mut State)) -> El {
    let hovered = is_hovered(state, key);
    let label_w = (text_width_px(label, FS_TINY, false) + 1.0).ceil();
    crate::view::widgets::press::Pressable::new(key, label.to_owned())
        .rest(if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(label_w + 12.0), Size::Fixed(24.0))
                .radius(RADIUS_SM)
                .center()
                .child(fixed_label_medium(
                    label,
                    FS_TINY,
                    if hovered { fg_text() } else { muted() },
                    15.0,
                )),
            move |s: &mut State| action(s),
        )
}

/// Header and loading row while the first workspace scan runs; the list itself is still empty.
pub(in crate::view) fn workspaces_scanning(state: &State, width: f32) -> Vec<El> {
    let view = state.workspace_list_view();
    let scanning = view.scanning;
    let note = if scanning {
        tr("board.scanning")
    } else {
        tr("sidebar_home.workspaces.no_projects")
    };
    vec![
        col()
            .key("sidebar.projects")
            .size(
                Size::Grow(1.0),
                Size::Fixed(crate::state::WORKSPACE_HEADER_H + WORKSPACE_NOTE_H),
            )
            .padding(edges(SIDEBAR_INSET, 4.0, SIDEBAR_INSET, 0.0))
            .child(section_header(
                state,
                view.group_by != GroupBy::None,
                &crate::state::i18n::tr_source(view.sort.label()),
                width - SIDEBAR_INSET * 2.0,
            ))
            .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
            .child(
                row()
                    .key("workspaces.scanning")
                    .role("status")
                    .label(note.clone())
                    .size(Size::Grow(1.0), Size::Fixed(WORKSPACE_NOTE_H))
                    .padding(Edges::xy(8.0, 0.0))
                    .gap(6.0)
                    .align(Align::Center)
                    .children(
                        scanning.then(|| El::icon(icons::svg(AppIcon::Refresh), ICON_SM, muted())),
                    )
                    .child(fixed_label(
                        &fit_text(&note, FS_CAPTION, (width - 120.0).max(40.0), false),
                        FS_CAPTION,
                        muted(),
                        16.0,
                    ))
                    .children((!scanning).then(spacer))
                    .children((!scanning).then(|| {
                        sidebar_text_button(
                            state,
                            "workspaces.empty.add_project",
                            &tr("sidebar_home.landing.add_project"),
                            State::open_add_repo,
                        )
                    })),
            ),
    ]
}

/// The workspace list header: section title and fold chevron, then the list controls and New
/// workspace flush right.
fn section_header(state: &State, grouped: bool, sort_label: &str, width: f32) -> El {
    let view = state.workspace_list_view();
    let title = if view.group_by == GroupBy::Repo {
        tr("shell.workspaces.projects")
    } else {
        tr("shell.workspaces.title")
    };
    // Title padding (8), the title, the fold chevron box (4 + 20) and 4 of air.
    let title_w = text_width_px(&title, crate::view::theme::FS_SMALL, true) + 1.0;
    let action_budget = (width - 8.0 - title_w - 24.0 - 4.0).max(0.0);
    let max_actions = if width < 380.0 {
        1
    } else {
        ((action_budget / 28.0).floor() as usize).clamp(1, 5)
    };
    let group_label = crate::state::i18n::tr_source(view.group_by.label());
    // At rest only New workspace shows; the list controls fade in while the header is hovered.
    let keys = [
        "section.workspaces.toggle",
        "workspaces.group",
        "workspaces.sort",
        "workspaces.board",
        "workspaces.cleanup",
        "workspaces.new",
    ];
    let reveal = keys.iter().any(|key| is_hovered(state, key));
    let mut actions: Vec<El> = Vec::new();
    if max_actions >= 3 && reveal {
        actions.push(section_action(
            state,
            if grouped {
                nav_icons::FOLDER_TREE
            } else {
                nav_icons::LIST
            },
            "workspaces.group",
            group_label,
            14.0,
            grouped,
            |s| s.toggle_workspace_group_by(),
        ));
    }
    if max_actions >= 2 && reveal {
        actions.push(section_action(
            state,
            nav_icons::ARROW_UP_DOWN,
            "workspaces.sort",
            sort_label.to_owned(),
            14.0,
            false,
            |s| s.cycle_workspace_sort(),
        ));
    }
    if max_actions >= 4 && reveal {
        actions.push(section_action(
            state,
            nav_icons::BOARD,
            "workspaces.board",
            tr("shell.workspaces.board"),
            14.0,
            false,
            |s| s.open_board(),
        ));
    }
    if max_actions >= 5 && reveal {
        actions.push(section_action(
            state,
            nav_icons::BRUSH_CLEANING,
            "workspaces.cleanup",
            tr("shell.workspaces.cleanup"),
            14.0,
            false,
            |s| s.open_cleanup(),
        ));
    }
    actions.push(section_action(
        state,
        icons::svg(AppIcon::Plus),
        "workspaces.new",
        tr("shell.workspaces.add_menu"),
        14.0,
        false,
        State::open_projects_add_menu,
    ));
    section_head(
        state,
        &title,
        crate::state::SidebarSection::Projects,
        "workspaces",
        None,
        &keys[1..],
        actions,
    )
}

fn monogram(name: &str) -> String {
    let mut letters = name
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect::<String>();
    if letters.is_empty() {
        letters.push_str(&tr("forge.tasks.kind.pr"));
    }
    letters
}

/// The repository badge: violet at 20% over the sidebar.
fn monogram_fill() -> Color {
    rt::MONOGRAM_FILL.get()
}

fn monogram_ink() -> Color {
    rt::MONOGRAM_INK.get()
}

/// A repository header: a 16px monogram badge and the bold project name; a fold chevron (while
/// folded or hovered) and New workspace show at the right. Pressing the name folds the group.
fn group_header(
    state: &State,
    index: usize,
    group: &crate::state::WorkspaceGroupView,
    inner: f32,
) -> El {
    let key = format!("workspaces.repo.{index}");
    let new_key = format!("workspaces.repo.new.{index}");
    let hovered = is_hovered(state, &key) || is_hovered(state, &new_key);
    let name = fit_text(
        &group.name,
        FS_BODY,
        (inner - 6.0 - 16.0 - 6.0 - 52.0).max(40.0),
        true,
    );
    let root = group.root.clone();
    let new_root = group.root.clone();
    let letters = monogram(&group.name);
    let letters_w = crate::view::text::text_width_px_weight(&letters, 10.0, FontWeight::SemiBold);
    let badge = row()
        .key(format!("workspaces.repo.badge.{index}"))
        .size(Size::Fixed(16.0), Size::Fixed(16.0))
        .radius(RADIUS_XS)
        .fill(monogram_fill())
        .center()
        .child(
            El::text(letters, FS_3XS, monogram_ink())
                .semibold()
                .size(Size::Fixed(letters_w), Size::Fixed(14.0)),
        );
    let show_chevron = hovered || group.collapsed;
    let toggle = crate::view::widgets::press::Pressable::new(key, {
        let action = if group.collapsed {
            tr("shell.workspaces.expand")
        } else {
            tr("shell.workspaces.collapse")
        };
        tr_args(
            "a11y_i18n.plural.shell.workspaces.group_aria",
            &[
                ("action", Arg::Str(&action)),
                ("name", Arg::Str(&group.name)),
                ("n", Arg::Usize(group.total)),
            ],
        )
    })
    .access(lumen_framework::AccessInfo::default().with_expanded(!group.collapsed))
    .build(
        row()
            .size(Size::Grow(1.0), Size::Fixed(GROUP_ROW_H))
            .radius(RADIUS_SM)
            .padding(edges(6.0, 0.0, 0.0, 0.0))
            .gap(6.0)
            .align(Align::Center)
            .child(badge)
            .child(sized_label(
                name,
                FS_BODY,
                fg_text(),
                18.0,
                FontWeight::SemiBold,
                true,
            ))
            .child(spacer())
            .then_if(show_chevron, |el| {
                el.child(crate::view::widgets::disclosure_chevron(
                    format!("ws.group.chevron.{}", group.name),
                    !group.collapsed,
                    12.0,
                    muted(),
                ))
            }),
        move |s: &mut State| s.toggle_workspace_group(&root),
    );
    let new_hovered = is_hovered(state, &new_key);
    // A carried project header dims in place and a line marks where it would land.
    let drag = state.project_drag();
    let carried = drag.is_some_and(|(dragged, _)| dragged == group.root);
    let drop_line = drag
        .and_then(|(_, over)| over)
        .filter(|(target, _)| *target == group.root)
        .map(|(_, after)| after);
    row()
        .size(Size::Grow(1.0), Size::Fixed(WORKSPACE_GROUP_H))
        .padding(edges(0.0, 0.0, 0.0, WORKSPACE_CARD_GAP))
        .align(Align::Center)
        .gap(2.0)
        .child(if carried {
            toggle.fill(fg_u8(ALPHA_HOVER))
        } else {
            toggle
        })
        .children(drop_line.map(|after| {
            crate::view::widgets::drag::DropIndicator::line(
                &format!("ws.project.drop.{index}"),
                crate::view::widgets::drag::ResizeOrientation::Horizontal,
                inner,
                2.0,
            )
            .position(0.0, if after { GROUP_ROW_H - 2.0 } else { 0.0 })
            .color(t().primary)
            .build()
        }))
        .then_if(hovered, |el| {
            el.child(
                crate::view::widgets::controls::icon_button(
                    state,
                    IconButtonSpec::new(
                        &new_key,
                        &tr("shell.workspaces.new"),
                        icons::svg(AppIcon::Plus),
                    )
                    .chip(20.0)
                    .icon_size(ICON_SM)
                    .ink(if new_hovered { fg_text() } else { muted() })
                    .radius(crate::view::theme::RADIUS_MD),
                    move |s: &mut State| s.new_workspace_in_project(&new_root),
                )
                .then_if(new_hovered, |el| el.fill(fg_u8(ALPHA_HOVER))),
            )
        })
}

fn note_row(
    state: &State,
    text: &str,
    key: &str,
    width: f32,
    action: Option<fn(&mut State)>,
) -> El {
    let mut note = row()
        .key(key)
        .size(Size::Grow(1.0), Size::Fixed(WORKSPACE_NOTE_H))
        .padding(Edges::xy(8.0, 0.0))
        .align(Align::Center)
        .radius(RADIUS_SM)
        .child(fixed_label(
            &fit_text(text, FS_CAPTION, (width - 16.0).max(24.0), false),
            FS_CAPTION,
            muted(),
            16.0,
        ));
    if let Some(action) = action {
        note = note
            .role("button")
            .label(text.to_owned())
            .focusable(true)
            .on_press(move |s: &mut State| action(s))
            .hover_wash(state);
    }
    note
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
            crate::view::widgets::press::Pressable::new(key, &aria)
                .rest(if selected {
                    fg_u8(ALPHA_TINT)
                } else if hovered {
                    fg_u8(ALPHA_HOVER)
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .checked(selected)
                        .size(Size::Fixed(text_w + 12.0), Size::Fixed(20.0))
                        .radius(RADIUS_SM)
                        .center()
                        .child(
                            El::text(text, FS_TINY, if selected { fg_text() } else { muted() })
                                .size(Size::Fixed(text_w + 1.0), Size::Fixed(15.0)),
                        ),
                    move |s: &mut State| s.set_workspace_view(filter),
                ),
        );
    }
    line
}

/// Tone of the attention state: the "Needs you" pill and its orange status dot.
fn attention_ink() -> Color {
    rt::ATTENTION_INK.get()
}

fn attention_fill() -> Color {
    rt::ATTENTION_FILL.get()
}

/// The status dot of an agent mark; `None` while it sits done (the glyph stands alone).
pub(super) fn mark_dot(state: AgentMarkState) -> Option<Color> {
    match state {
        AgentMarkState::Working => Some(rt::AGENT_WORKING_DOT),
        AgentMarkState::Waiting => Some(rt::AGENT_WAITING_DOT.get()),
        AgentMarkState::Failed => Some(rt::AGENT_FAILED_DOT.get()),
        AgentMarkState::Done => None,
    }
}

/// The agent glyph tone: the muted foreground, a touch dimmer than text.
fn glyph_ink() -> Color {
    rt::AGENT_GLYPH.get()
}

/// The spinner arc while an agent works.
fn working_ink() -> Color {
    rt::AGENT_WORKING_ARC.get()
}

/// Elapsed time label tone: muted at 70%; sleeping rows dim it further.
fn time_ink(sleeping: bool, unread: bool) -> Color {
    if unread {
        fg_text()
    } else if sleeping {
        rt::TIME_SLEEPING.get()
    } else {
        crate::theme_tokens::mix(muted(), sidebar_surface(), 70.0)
    }
}

fn sleeping_title_ink() -> Color {
    rt::SLEEPING_TITLE.get()
}

fn sleeping_moon_ink() -> Color {
    rt::SLEEPING_MOON.get()
}

/// Compact elapsed time (`now`, `40m`, `2h`, `3d`) since the last activity.
pub(super) fn elapsed_label(activity: Option<u64>) -> String {
    let Some(stamp) = activity else {
        return String::new();
    };
    let now = lumen_core::timeutil::now_secs();
    let mins = now.saturating_sub(stamp) / 60;
    if mins < 1 {
        "now".to_owned()
    } else if mins < 60 {
        format!("{mins}m")
    } else if mins < 60 * 24 {
        format!("{}h", mins / 60)
    } else {
        format!("{}d", mins / (60 * 24))
    }
}

/// The review icon tone: merged is violet, an open request takes its checks' tone (green when
/// they pass or there are none), draft and closed stay muted.
fn pr_view_color(pr: &crate::state::WorkspacePr) -> Color {
    let dark = t().dark;
    match pr.state_label() {
        "merged" => {
            if dark {
                rt::PR_MERGED.dark
            } else {
                rt::PR_MERGED.light
            }
        }
        "draft" | "closed" => crate::theme_tokens::mix(muted(), sidebar_surface(), 80.0),
        _ => match pr.checks_tone() {
            Some("failure") => {
                if dark {
                    rt::PR_FAILURE.dark
                } else {
                    rt::PR_FAILURE.light
                }
            }
            Some("pending") => {
                if dark {
                    rt::PR_PENDING.dark
                } else {
                    rt::PR_PENDING.light
                }
            }
            Some("cancelled") => crate::theme_tokens::mix(muted(), sidebar_surface(), 80.0),
            _ => {
                if dark {
                    rt::PR_SUCCESS.dark
                } else {
                    rt::PR_SUCCESS.light
                }
            }
        },
    }
}

fn pr_view_glyph(pr: &crate::state::WorkspacePr) -> &'static str {
    match pr.state_label() {
        "merged" => agent_glyphs::PR_MERGED,
        "closed" => agent_glyphs::PR_CLOSED,
        "draft" => agent_glyphs::PR_DRAFT,
        _ => agent_glyphs::PR_OPEN,
    }
}

fn card_fill(active: bool, hovered: bool) -> Color {
    let dark = t().dark;
    if active {
        fg_u8(if dark { 23 } else { 19 })
    } else if hovered {
        fg_u8(if dark { 14 } else { 11 })
    } else {
        Color::TRANSPARENT
    }
}

/// Display name of an agent glyph id, for tooltips and the accessible label.
pub(in crate::view) fn glyph_name(glyph: &str) -> String {
    match glyph {
        "anthropic" | "claude" => "Claude", // i18n-ignore
        "openai" | "codex" => "Codex",      // i18n-ignore
        "google" | "gemini" => "Gemini",    // i18n-ignore
        "ollama" | "local" => "Ollama",     // i18n-ignore
        "opencode" => "OpenCode",           // i18n-ignore
        "aider" => "Aider",                 // i18n-ignore
        "goose" => "Goose",                 // i18n-ignore
        "copilot" => "Copilot",             // i18n-ignore
        "cursor-agent" => "Cursor",         // i18n-ignore
        "droid" => "Droid",                 // i18n-ignore
        "amp" => "Amp",                     // i18n-ignore
        _ => "Lumen",                       // i18n-ignore // i18n-ignore
    }
    .to_owned()
}

pub(super) fn mark_state_label(state: AgentMarkState) -> String {
    tr(match state {
        AgentMarkState::Working => "shell.workspaces.mark_working",
        AgentMarkState::Waiting => "shell.workspaces.mark_waiting",
        AgentMarkState::Done => "shell.workspaces.mark_done",
        AgentMarkState::Failed => "shell.workspaces.mark_failed",
    })
}

/// "Claude working" (with " x2" for two of them): the label behind one mark.
pub(in crate::view) fn mark_label(mark: &AgentMark) -> String {
    let label = tr_args(
        "shell.workspaces.mark_aria",
        &[
            ("agent", Arg::Str(&glyph_name(&mark.glyph))),
            ("state", Arg::Str(&mark_state_label(mark.state))),
        ],
    );
    if mark.count > 1 {
        format!("{label} x{}", mark.count) // i18n-ignore
    } else {
        label
    }
}

/// One agent on the card's second line: its glyph in a 14px box and the status dot in the
/// box's bottom-right corner, 2px past the edge.
fn agent_mark(mark: &AgentMark, index: usize, row_index: usize) -> El {
    let mut glyph = row()
        .key(format!("ws.mark.{row_index}.{index}"))
        .size(Size::Fixed(14.0), Size::Fixed(14.0))
        .center()
        .child(El::icon(
            agent_glyphs::glyph_svg(&mark.glyph),
            ICON_SM,
            glyph_ink(),
        ));
    if let Some(color) = mark_dot(mark.state) {
        let dot = row()
            .size(Size::Fixed(6.0), Size::Fixed(6.0))
            .radius(RADIUS_CHIP)
            .fill(color)
            .absolute(10.0, 10.0);
        // A working agent's dot breathes between full and half opacity, six steps a second.
        glyph = glyph.child(if mark.state == AgentMarkState::Working {
            dot.pulse_stepped(0.0)
        } else {
            dot
        });
    }
    glyph
}

/// The elapsed time, right-aligned in its 25px box.
fn time_label(text: &str, color: Color, medium: bool) -> El {
    // The text box is a pixel narrower than the text so the last glyph ends at the box edge.
    let label = El::text(text.to_owned(), FS_3XS, color).size(
        Size::Fixed(text_width_px(text, FS_3XS, false) - 1.0),
        Size::Fixed(TIME_H),
    );
    row()
        .size(Size::Fixed(TIME_W), Size::Fixed(TIME_H))
        .justify(Justify::End)
        .align(Align::Center)
        .child(if medium { label.medium() } else { label })
}

/// Width of the "Needs you" pill: its text at 10px semibold and 6px either side.
fn pill_width() -> f32 {
    text_width_px(&tr("shell.workspaces.needs_you"), FS_3XS, true) + 18.0
}

/// The "Needs you" pill: orange at 15% with the orange-300 / orange-700 text.
fn needs_you_pill() -> El {
    let pill = tr("shell.workspaces.needs_you");
    let text_w = pill_width() - 17.0;
    row()
        .size(Size::Fixed(pill_width()), Size::Fixed(16.0))
        .radius(RADIUS_SM)
        .fill(attention_fill())
        .center()
        .child(
            El::text(pill, FS_3XS, attention_ink())
                .semibold()
                .size(Size::Fixed(text_w), Size::Fixed(14.0)),
        )
}

/// One worktree card. Title row: name (bold while unread, dim while sleeping), then the "Needs
/// you" pill, a spinner while an agent works, a moon while it sleeps, and the elapsed time.
/// Second row (agents only): a glyph with a status dot per agent and the pull-request icon.
/// "Also changed in docs-pass: 2 files", saying so when the commits already conflict.
pub(super) fn overlap_text(found: &crate::state::RowOverlap) -> String {
    let key = if found.conflicts {
        "review_loop.overlap.conflicts"
    } else {
        "review_loop.overlap.files"
    };
    tr_args(
        key,
        &[
            ("names", Arg::Str(&found.with.join(", "))),
            ("files", Arg::Str(&found.files.join(", "))),
        ],
    )
}

fn workspace_card(
    state: &State,
    index: usize,
    row_view: &WorkspaceRowView,
    inner: f32,
    dragging: bool,
    drop_target: bool,
) -> El {
    let open_key = format!("ws.open.{index}");
    // A child worktree sits one step in under its parent.
    let indent = row_view.depth as f32 * 12.0;
    let full_inner = inner;
    let inner = (inner - indent).max(60.0);
    let hovered = is_hovered(state, &open_key);
    let two_line = crate::state::row_two_line(row_view);
    let card_h = crate::state::card_height(row_view);
    let dim_row = row_view.sleeping || row_view.archived;
    let working = row_view
        .marks
        .iter()
        .any(|mark| mark.state == AgentMarkState::Working)
        || row_view.busy;
    let waiting = row_view.needs_you
        || row_view
            .marks
            .iter()
            .any(|mark| mark.state == AgentMarkState::Waiting);
    let pr_label = row_view.pr.as_ref().map(crate::state::WorkspacePr::label);
    let time = elapsed_label(row_view.activity);
    let overlap = row_view.overlap.as_ref().map(overlap_text);
    // The right cluster of the title row, measured for the title's budget.
    let mut cluster_w = CLUSTER_PAD;
    let mut cluster: Vec<El> = Vec::new();
    if waiting {
        cluster_w += pill_width() + 4.0;
        cluster.push(needs_you_pill());
    }
    if working && !waiting {
        cluster_w += 12.0;
        cluster.push(crate::view::widgets::working_spinner(12.0, working_ink()));
    } else {
        if dim_row {
            cluster_w += 14.0 + 4.0;
            cluster.push(
                row()
                    .size(Size::Fixed(14.0), Size::Fixed(14.0))
                    .center()
                    .child(El::icon(nav_icons::MOON, ICON_SM, sleeping_moon_ink())),
            );
        }
        if row_view.muted {
            cluster_w += 14.0 + 4.0;
            cluster.push(
                row()
                    .size(Size::Fixed(14.0), Size::Fixed(14.0))
                    .center()
                    .child(El::icon(nav_icons::BELL_OFF, ICON_SM, muted())),
            );
        }
        if !two_line && let Some(pr) = &row_view.pr {
            cluster_w += 14.0 + 4.0;
            cluster.push(El::icon(pr_view_glyph(pr), ICON_MD, pr_view_color(pr)));
        }
        if !time.is_empty() && inner >= 170.0 {
            cluster_w += TIME_W;
            cluster.push(time_label(
                &time,
                time_ink(dim_row, row_view.unread),
                row_view.unread,
            ));
        }
    }
    if let Some(found) = &row_view.overlap {
        cluster_w += 14.0 + 4.0;
        cluster.push(El::icon(
            icons::svg(AppIcon::TriangleAlert),
            ICON_SM,
            if found.conflicts { red() } else { yellow() },
        ));
    }
    // The button itself sits above the card; this keeps the title clear of it.
    if row_view.runnable {
        cluster_w += RUN_BUTTON_W + 4.0;
        cluster.push(row().size(Size::Fixed(RUN_BUTTON_W), Size::Fixed(RUN_BUTTON_W)));
    }
    let title_budget = (inner - 20.0 - cluster_w - 8.0).max(0.0);
    let bold = row_view.unread;
    let title = fit_text(&row_view.name, FS_BODY, title_budget, bold);
    let title_color = if dim_row {
        sleeping_title_ink()
    } else {
        fg_text()
    };
    let row1 = row()
        .size(Size::Grow(1.0), Size::Fixed(TITLE_ROW_H))
        .padding(edges(0.0, 0.0, CLUSTER_PAD, 0.0))
        .align(Align::Center)
        .gap(4.0)
        .child(sized_label(
            title,
            FS_BODY,
            title_color,
            TITLE_ROW_H - 1.0,
            if bold {
                FontWeight::SemiBold
            } else {
                FontWeight::Regular
            },
            bold,
        ))
        .child(spacer())
        .children(cluster);
    let row2_h = if row_view.pr.is_some() { 24.0 } else { 16.0 };
    let body_h = if two_line {
        TITLE_ROW_H + 6.0 + row2_h
    } else {
        TITLE_ROW_H
    };
    let mut body = col()
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .gap(6.0)
        .child(row1);
    if two_line {
        let mut row2 = row()
            .size(Size::Grow(1.0), Size::Fixed(row2_h))
            .padding(edges(0.0, 0.0, CLUSTER_PAD, 0.0))
            .align(Align::Center)
            .gap(2.0);
        let shown: Vec<&AgentMark> = row_view.marks.iter().take(4).collect();
        for (mark_index, mark) in shown.iter().enumerate() {
            row2 = row2.child(agent_mark(mark, mark_index, index));
        }
        if row_view.marks.len() > shown.len() {
            row2 = row2.child(
                row()
                    .size(Size::Fixed(14.0), Size::Fixed(14.0))
                    .center()
                    .child(El::icon(nav_icons::ELLIPSIS, ICON_SM, muted())),
            );
        }
        row2 = row2.child(spacer());
        if let Some(pr) = &row_view.pr {
            row2 = row2.child(
                row()
                    .key(format!("ws.pr.{index}"))
                    .size(Size::Fixed(24.0), Size::Fixed(24.0))
                    .center()
                    .child(El::icon(pr_view_glyph(pr), ICON_MD, pr_view_color(pr))),
            );
        }
        body = body.child(row2);
    }
    let path = row_view.path.clone();
    let pr_aria = row_view
        .pr
        .as_ref()
        .map(|pr| {
            let checks = pr.ci_label();
            let checks = if checks.is_empty() {
                String::new()
            } else {
                tr_args(
                    "shell.workspaces.pr_checks",
                    &[("checks", Arg::Str(&checks))],
                )
            };
            tr_args(
                "shell.workspaces.pr_aria",
                &[
                    ("label", Arg::Str(pr_label.as_deref().unwrap_or_default())),
                    ("state", Arg::Str(&pr.state_text())),
                    ("checks", Arg::Str(&checks)),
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
    let mut label = tr_args(
        "shell.workspaces.card_aria",
        &[
            ("name", Arg::Str(&row_view.name)),
            ("branch", Arg::Str(&branch_label)),
            ("current", Arg::Str(&current)),
            ("pr", Arg::Str(&pr_aria)),
        ],
    );
    for mark in &row_view.marks {
        label.push_str(&format!(" · {}", mark_label(mark)));
    }
    if row_view.needs_you {
        label.push_str(&format!(" · {}", tr("shell.workspaces.needs_you")));
    }
    if let Some(text) = &overlap {
        label.push_str(&format!(" · {text}")); // i18n-ignore
    }
    let pad_y = if two_line { 7.0 } else { 9.0 };
    let main = crate::view::widgets::press::Pressable::new(open_key, label)
        .rest(if dragging {
            fg_u8(ALPHA_HOVER)
        } else {
            card_fill(
                row_view.active || state.workspace_selected(&row_view.path),
                hovered,
            )
        })
        .build(
            row()
                .role("listitem")
                .selected(row_view.active || state.workspace_selected(&row_view.path))
                .size(Size::Grow(1.0), Size::Fixed(card_h))
                .radius(RADIUS_LG)
                .padding(edges(11.0, pad_y, 9.0, pad_y))
                .align(Align::Center)
                .child(body),
            move |s: &mut State| s.press_workspace_row(&path),
        );
    let mut card = row()
        .key(format!("ws.card.{index}"))
        .size(Size::Grow(1.0), Size::Fixed(card_h + WORKSPACE_CARD_GAP))
        .padding(edges(indent, 0.0, 0.0, WORKSPACE_CARD_GAP))
        .child(main);
    if let Some(serial) = state.workspace_reveal_serial(&row_view.path) {
        card = card.child(workspace_reveal_glow(
            format!("ws.reveal.{serial}"),
            inner,
            card_h,
            RADIUS_LG,
            lumen_framework::Flash::workspace_reveal(),
        ));
    }
    if row_view.runnable {
        let path = row_view.path.clone();
        let (icon, text, tint) = if row_view.running {
            (AppIcon::Stop, tr("review_loop.run.stop"), red())
        } else {
            (AppIcon::Play, tr("review_loop.run.start"), muted())
        };
        card = card.child(
            crate::view::widgets::press::Pressable::new(format!("ws.run.{index}"), text)
                .build(
                    row()
                        .size(Size::Fixed(RUN_BUTTON_W), Size::Fixed(RUN_BUTTON_W))
                        .radius(RADIUS_SM)
                        .center()
                        .child(El::icon(icons::svg(icon), ICON_SM, tint)),
                    move |s: &mut State| s.toggle_worktree_run(&path),
                )
                .absolute(inner - 9.0 - CLUSTER_PAD - RUN_BUTTON_W, pad_y),
        );
    }
    // While a card is carried, three hit zones cover this one: the gutters above and below
    // reorder, the body nests. They are real buttons so they win the hover over the card.
    if state.workspace_drag_paths().0.is_some() && !dragging {
        let gutter = (card_h * 0.2).min(8.0);
        let zone = |name: &str, y: f32, h: f32| {
            crate::view::widgets::press::Pressable::new(
                format!("ws.zone.{name}.{index}"),
                String::new(),
            )
            .frame(row())
            .size(Size::Fixed(inner), Size::Fixed(h))
            .absolute(0.0, y)
        };
        card = card
            .child(zone("before", 0.0, gutter))
            .child(zone("nest", gutter, (card_h - gutter * 2.0).max(1.0)))
            .child(zone("after", card_h - gutter, gutter + WORKSPACE_CARD_GAP));
    }
    if drop_target {
        use crate::state::WorkspaceDropZone;
        let primary = t().primary;
        card = match state.workspace_drag_zone() {
            WorkspaceDropZone::Nest => card.child(
                row()
                    .key(format!("ws.nest.{index}"))
                    .role("presentation")
                    .size(Size::Fixed(inner), Size::Fixed(card_h))
                    .absolute(0.0, 0.0)
                    .radius(RADIUS_LG)
                    .fill(wash(primary, 32))
                    .border(primary, 1.0),
            ),
            zone => card.child(
                crate::view::widgets::drag::DropIndicator::line(
                    &format!("ws.drop.{index}"),
                    crate::view::widgets::drag::ResizeOrientation::Horizontal,
                    full_inner,
                    2.0,
                )
                .position(
                    0.0,
                    if zone == WorkspaceDropZone::After {
                        card_h + WORKSPACE_CARD_GAP - 2.0
                    } else {
                        0.0
                    },
                )
                .color(primary)
                .build(),
            ),
        };
    }
    card
}
