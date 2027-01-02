//! Section and project headers, and the empty states.

use super::*;
use crate::theme_tokens::{SPACE_2XS, SPACE_MD, SPACE_SM, SPACE_XS};
use crate::view::text::monogram;
use crate::view::theme::{
    ALPHA_HOVER, CONTROL_COMPACT, FS_BODY, FS_CAPTION, FS_SMALL, ICON_MD, ICON_SM, LINE_H_BODY,
    LINE_H_SMALL, RADIUS_MD, RADIUS_SM, RADIUS_XS, fg_text, muted, reading_height, reading_line,
};
use crate::view::widgets::line_label;

pub(super) fn empty_text(section: &WorkspaceSection) -> String {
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
pub(super) fn empty_row(state: &State, section: &WorkspaceSection, inner: f32) -> El {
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
    let action_w = text_width_px(&action_label, FS_CAPTION, false) + 14.0;
    let said = if none_added {
        tr("sidebar_home.workspaces.no_projects")
    } else {
        empty_text(section)
    };
    // Two lines beside the action, which is the room the row already has.
    let text_w = (inner - 16.0 - action_w - 8.0).max(40.0);
    let mut lines = crate::view::text::wrap_to_width(&said, FS_SMALL, text_w, false);
    if lines.len() > 2 {
        let rest = lines.split_off(1).join(" ");
        lines.push(fit_text(&rest, FS_SMALL, text_w, false));
    }
    let words = lines.iter().fold(
        col().size(
            Size::Fixed(text_w),
            Size::Fixed(reading_height(FS_SMALL, lines.len())),
        ),
        |words, line| {
            words.child(fixed_label(
                line,
                FS_SMALL,
                muted(),
                reading_line(FS_SMALL, lines.len()),
            ))
        },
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
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .child(words)
        .child(spacer())
        .child(action)
}

/// Width of a [`sidebar_text_button`] with `label`.
fn sidebar_text_button_w(label: &str) -> f32 {
    (text_width_px(label, FS_CAPTION, true) + 1.0).ceil() + 12.0
}

/// A compact text action at the trailing edge of an empty-state row.
pub(super) fn sidebar_text_button(
    state: &State,
    key: &str,
    label: &str,
    action: fn(&mut State),
) -> El {
    use crate::view::widgets::controls::{Button, ButtonSpec, ButtonVariant};
    let spec = ButtonSpec::new(key, label)
        .variant(ButtonVariant::Ghost)
        .height(CONTROL_COMPACT)
        .width(sidebar_text_button_w(label))
        .font(FS_CAPTION)
        .radius(RADIUS_SM);
    Button::new(spec)
        .on_press(move |s: &mut State| action(s))
        .build(state)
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
    let add_label = tr("sidebar_home.landing.add_project");
    // The note gives way to the button: both row paddings, and the gaps around the spacer.
    let note_w = (width
        - 2.0 * SIDEBAR_INSET
        - SPACE_MD
        - SPACE_2XS
        - 2.0 * SPACE_SM
        - sidebar_text_button_w(&add_label))
    .max(40.0);
    vec![
        col()
            .key("sidebar.projects")
            .size(
                Size::Grow(1.0),
                Size::Fixed(crate::state::WORKSPACE_HEADER_H + WORKSPACE_NOTE_H),
            )
            .padding(edges(SIDEBAR_INSET, SPACE_XS, SIDEBAR_INSET, 0.0))
            // An empty list offers one way to add: the row below, not the header's button too.
            .child(section_header(
                state,
                view.group_by != GroupBy::None,
                &lumen_i18n::tr_source(view.sort.label()),
                width - SIDEBAR_INSET * 2.0,
                scanning,
            ))
            .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
            .child(
                row()
                    .key("workspaces.scanning")
                    .role("status")
                    .label(note.clone())
                    .size(Size::Grow(1.0), Size::Fixed(WORKSPACE_NOTE_H))
                    // The trailing button's own padding completes the 8px inset.
                    .padding(edges(SPACE_MD, 0.0, SPACE_2XS, 0.0))
                    .gap(SPACE_SM)
                    .align(Align::Center)
                    .children(
                        scanning.then(|| El::icon(icons::svg(AppIcon::Refresh), ICON_SM, muted())),
                    )
                    .child(line_label(
                        &fit_text(&note, FS_SMALL, note_w, false),
                        FS_SMALL,
                        muted(),
                    ))
                    .children((!scanning).then(spacer))
                    .children((!scanning).then(|| {
                        sidebar_text_button(
                            state,
                            "workspaces.empty.add_project",
                            &add_label,
                            State::open_add_repo,
                        )
                    })),
            ),
    ]
}

/// The workspace list header: section title and fold chevron, then the list controls and New
/// workspace flush right.
pub(super) fn section_header(
    state: &State,
    grouped: bool,
    sort_label: &str,
    width: f32,
    offer_new: bool,
) -> El {
    let view = state.workspace_list_view();
    let title = if view.group_by == GroupBy::Repo {
        tr("shell.workspaces.projects")
    } else {
        tr("shell.workspaces.title")
    };
    // Title padding (8), the title, the fold chevron box (4 + 20) and 4 of air.
    let title_w = text_width_px(&title, FS_SMALL, true) + 1.0;
    let action_budget = (width - 8.0 - title_w - 24.0 - 4.0).max(0.0);
    let max_actions = if width < 380.0 {
        1
    } else {
        ((action_budget / 28.0).floor() as usize).clamp(1, 5)
    };
    let group_label = lumen_i18n::tr_source(view.group_by.label());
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
            ICON_MD,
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
            ICON_MD,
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
            ICON_MD,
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
            ICON_MD,
            false,
            |s| s.open_cleanup(),
        ));
    }
    if offer_new {
        actions.push(section_action(
            state,
            icons::svg(AppIcon::Plus),
            "workspaces.new",
            tr("shell.workspaces.add_menu"),
            ICON_MD,
            false,
            State::open_projects_add_menu,
        ));
    }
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

/// The repository badge: violet at 20% over the sidebar.
pub(super) fn monogram_fill() -> Color {
    rt::MONOGRAM_FILL.get()
}

pub(super) fn monogram_ink() -> Color {
    rt::MONOGRAM_INK.get()
}

/// A repository header: a 16px badge with the project's letter and the bold project name; a fold chevron (while
/// folded or hovered) and New workspace show at the right. Pressing the name folds the group.
pub(super) fn group_header(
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
    let letters_w =
        crate::view::text::text_width_px_weight(&letters, FS_CAPTION, FontWeight::SemiBold);
    let badge = row()
        .key(format!("workspaces.repo.badge.{index}"))
        .size(Size::Fixed(LINE_H_SMALL), Size::Fixed(LINE_H_SMALL))
        .radius(RADIUS_XS)
        .fill(monogram_fill())
        .center()
        .child(
            El::text(letters, FS_CAPTION, monogram_ink())
                .semibold()
                .size(Size::Fixed(letters_w), Size::Fixed(LINE_H_SMALL)),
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
            .padding(edges(SPACE_SM, 0.0, 0.0, 0.0))
            .gap(SPACE_SM)
            .align(Align::Center)
            .child(badge)
            .child(sized_label(
                name,
                FS_BODY,
                fg_text(),
                LINE_H_BODY,
                FontWeight::SemiBold,
            ))
            .child(spacer())
            .then_if(show_chevron, |el| {
                el.child(crate::view::widgets::disclosure_chevron(
                    format!("ws.group.chevron.{}", group.name),
                    !group.collapsed,
                    ICON_SM,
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
        .gap(SPACE_2XS)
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
            .color(t().accent)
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
                    .radius(RADIUS_MD),
                    move |s: &mut State| s.new_workspace_in_project(&new_root),
                )
                .then_if(new_hovered, |el| el.fill(fg_u8(ALPHA_HOVER))),
            )
        })
}

pub(super) fn note_row(
    state: &State,
    text: &str,
    key: &str,
    width: f32,
    action: Option<fn(&mut State)>,
) -> El {
    let mut note = row()
        .key(key)
        .size(Size::Grow(1.0), Size::Fixed(WORKSPACE_NOTE_H))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .align(Align::Center)
        .radius(RADIUS_SM)
        .child(line_label(
            &fit_text(text, FS_SMALL, (width - 16.0).max(24.0), false),
            FS_SMALL,
            muted(),
        ));
    if let Some(action) = action {
        note = note
            .role("button")
            .control()
            .label(text.to_owned())
            .focusable(true)
            .on_press(move |s: &mut State| action(s))
            .hover_wash(state);
    }
    note
}
