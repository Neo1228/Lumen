//! App rail, sidebar header and search row, and the session rows of the sidebar.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{CenterTab, Session};
use crate::theme_tokens::{compact_density, dense, fg_u8};
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::shell::metrics::SEARCH_CARET_RESERVE_PX;
use crate::view::text::{fit_text, tail_chars, text_width};
use crate::view::theme::{
    FS_BODY, FS_CAPTION, FS_SMALL, LINE_H_MICRO, RADIUS_LG, RADIUS_MD, RADIUS_SM, RADIUS_XS,
    canvas, cyan, dim, edges, fg_body, fg_text, frame_divider, green, muted, sidebar_surface,
    yellow,
};
use crate::view::widgets::{
    fixed_label, fixed_label_medium, fixed_label_semibold, is_hovered, sized_label, spacer,
};
use lumen_framework::FontWeight;

/// Titlebar over the sidebar column: the traffic-light
/// gutter, the app name, then the sidebar toggle right after it. The `titlebar-app-name` chip is
/// `ml-2px mr-4px px-6px` around a 12px semibold name (margins folded into padding: there is no
/// margin in the layout model).
pub(in crate::view) fn left_header(state: &State, width: f32) -> El {
    let sidebar_visible = state.panels().sidebar_width > 0.0 && state.panels().sidebar_open;
    let pad_left = if cfg!(target_os = "macos") {
        82.0
    } else {
        10.0
    };
    let brand_w = text_width("lumen", FS_SMALL, true) + 1.0;
    let mut header = row()
        .key("titlebar.drag")
        .size(
            Size::Fixed(width),
            Size::Fixed(crate::theme_tokens::APP_HEADER_H),
        )
        .fill(sidebar_surface())
        .padding(edges(pad_left, 0.0, 12.0, 0.0))
        .align(Align::Center)
        .clip();
    if sidebar_visible {
        header = header
            .child(
                row()
                    .size(
                        Size::Fixed(6.0 + 18.0 + 6.0 + brand_w + 10.0),
                        Size::Fixed(24.0),
                    )
                    .padding(edges(6.0, 0.0, 10.0, 0.0))
                    .gap(6.0)
                    .align(Align::Center)
                    .child(lumen_mark(18.0))
                    .child(fixed_label_semibold(
                        "lumen",
                        FS_SMALL,
                        t().worktree_sidebar_foreground,
                        16.0,
                    )),
            )
            .child(sidebar_toggle_button(state))
            .child(spacer())
            .child(history_button(state, HistoryDir::Back))
            .child(history_button(state, HistoryDir::Forward));
    } else if width > 48.0 {
        header = header.child(sidebar_toggle_button(state));
    }
    header
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::view) enum HistoryDir {
    Back,
    Forward,
}

/// Sidebar toggle button: 12px arrow, `4px 5px` padding, foreground colour
/// while enabled, muted at 45% when there is nowhere to go (the button then does nothing).
pub(in crate::view) fn history_button(state: &State, dir: HistoryDir) -> El {
    let (key, label, icon, enabled) = match dir {
        HistoryDir::Back => (
            "nav.history.back",
            tr("shell.rail.go_back"),
            AppIcon::ArrowLeft,
            state.can_go_back_session(),
        ),
        HistoryDir::Forward => (
            "nav.history.forward",
            tr("shell.rail.go_forward"),
            AppIcon::ArrowRight,
            state.can_go_forward_session(),
        ),
    };
    let hovered = enabled && is_hovered(state, key);
    let tint = if hovered {
        fg_text()
    } else if enabled {
        t().worktree_sidebar_foreground
    } else {
        crate::theme_tokens::mix(muted(), sidebar_surface(), 45.0)
    };
    let mut button = row()
        .button(key, &label)
        .size(Size::Fixed(22.0), Size::Fixed(20.0))
        .radius(RADIUS_XS)
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .center()
        .child(El::icon(icons::svg(icon), 12.0, tint));
    button = match dir {
        _ if !enabled => button.focusable(false),
        HistoryDir::Back => button.on_press(|s: &mut State| s.go_back_session()),
        HistoryDir::Forward => button.on_press(|s: &mut State| s.go_forward_session()),
    };
    button
}

pub(in crate::view) fn sidebar_toggle_button(state: &State) -> El {
    let hovered = is_hovered(state, "nav.sidebar_toggle");
    row()
        .button("nav.sidebar_toggle", tr("shell.rail.toggle_sidebar"))
        .size(Size::Fixed(32.0), Size::Fixed(24.0))
        // main.css:2793 `.sidebar-toggle`: padding 4px 8px around a 16px glyph, radius 4px,
        // muted at rest and foreground + --accent fill on hover.
        .radius(RADIUS_XS)
        .fill(if hovered {
            t().accent
        } else {
            Color::TRANSPARENT
        })
        .center()
        .on_press(|s: &mut State| s.toggle_sidebar())
        .child(sidebar_icon(if hovered { fg_text() } else { muted() }))
}

pub(in crate::view) fn sidebar_icon(color: Color) -> El {
    El::icon(icons::svg(AppIcon::SidebarToggle), 16.0, color)
}

pub(in crate::view) fn rail(state: &State, height: f32) -> El {
    let mut rail = col()
        .size(
            Size::Fixed(crate::theme_tokens::RAIL_W),
            Size::Fixed(height),
        )
        .fill(sidebar_surface())
        .padding(Edges {
            left: 0.0,
            top: 8.0,
            right: 0.0,
            // Settings glyph spans y=900-914 over a status top at y=925 (box bottom 921),
            // 5px lower than an 8px pad.
            bottom: 3.0,
        })
        .gap(14.0)
        .align(Align::Center);
    // AppRailFrame `after:right-0`: a 1px divider on the rail's right edge (x=39), inset 10px
    // from the top and bottom, in the worktree-sidebar border color.
    rail = rail.child(
        col()
            .size(Size::Fixed(1.0), Size::Fixed((height - 20.0).max(0.0)))
            .fill(frame_divider())
            .absolute(crate::theme_tokens::RAIL_W - 1.0, 2.0), // 10px inset less the rail's 8px top padding
    );
    rail = rail
        .child(rail_button(
            state,
            "rail.workspaces",
            AppIcon::Workspaces,
            state.panels().sidebar_open,
            &tr("shell.rail.sessions"),
            |s: &mut State| s.toggle_sidebar(),
        ))
        .child(rail_button(
            state,
            "rail.inbox",
            AppIcon::Inbox,
            state.panels().center_tab == CenterTab::Inbox,
            &tr("shell.rail.inbox"),
            |s: &mut State| s.toggle_inbox(),
        ))
        .child(rail_button(
            state,
            "rail.terminal",
            AppIcon::Terminal,
            state.panels().center_tab == CenterTab::Terminal,
            &tr("shell.rail.terminal"),
            |s: &mut State| s.open_terminal(),
        ))
        .child(rail_button(
            state,
            "rail.agents",
            AppIcon::Bot,
            state.agent_catalog_open(),
            &tr("shell.rail.launch_agent"),
            |s: &mut State| s.open_agent_catalog(),
        ))
        .child(rail_button(
            state,
            "rail.split",
            AppIcon::Split,
            state.terminal_split_active(),
            &tr("shell.rail.split_terminal"),
            |s: &mut State| s.toggle_split_terminal(),
        ))
        .child(spacer())
        .child(rail_button(
            state,
            "rail.settings",
            AppIcon::Settings,
            state.panels().center_tab == CenterTab::Settings,
            &tr("shell.rail.settings"),
            |s: &mut State| s.show_settings(),
        ));
    rail
}

pub(in crate::view) fn rail_button(
    state: &State,
    key: &str,
    icon: AppIcon,
    active: bool,
    label: &str,
    action: fn(&mut State),
) -> El {
    let hovered = is_hovered(state, key);
    // App rail: inactive icons are muted-foreground at 80% opacity, active icon is foreground.
    let color = if active {
        fg_text()
    } else {
        crate::theme_tokens::mix(muted(), sidebar_surface(), 80.0)
    };
    let unread = key == "rail.inbox" && state.unread_count() > 0;
    let label_text = if unread {
        tr_args(
            "shell.rail.inbox_unread",
            &[("n", Arg::Usize(state.unread_count()))],
        )
    } else {
        label.to_owned()
    };
    let mut button = row()
        .button(key, label_text)
        .checked(active)
        .size(Size::Fixed(28.0), Size::Fixed(28.0))
        .radius(RADIUS_MD)
        .center()
        .on_press(action)
        .child(El::icon(icons::svg(icon), 15.0, color))
        .then_if(unread, |button| {
            button.child(
                row()
                    .size(Size::Fixed(5.0), Size::Fixed(5.0))
                    .absolute(18.0, 3.0)
                    .fill(t().chat_unread)
                    .radius(2.5),
            )
        });
    if active {
        button = button.fill(fg_u8(26));
    } else if hovered {
        button = button.fill(fg_u8(15));
    }
    row()
        .size(Size::Fixed(crate::theme_tokens::RAIL_W), Size::Fixed(28.0))
        .center()
        .child(button)
}

pub(in crate::view) fn sidebar_search_row(state: &State, width: f32) -> El {
    let raw_label = if state.input().searching {
        if state.input().search.is_empty() {
            tr("shell.rail.search_placeholder")
        } else {
            tail_chars(state.input().search, 28)
        }
    } else {
        tr("shell.rail.search")
    };
    let cursor_w = if state.input().searching {
        SEARCH_CARET_RESERVE_PX
    } else {
        0.0
    };
    let clear_w = if state.input().search.is_empty() {
        0.0
    } else {
        28.0
    };
    let label_budget = (width - 16.0 - 16.0 - 16.0 - 8.0 - cursor_w - clear_w - 2.0).max(40.0);
    let text_label = fit_text(&raw_label, FS_BODY, label_budget, false);
    // Sidebar nav rows: `px-2 gap-2 text-[13px] font-medium` in the sidebar
    // foreground at 60%, 16px icon; the typed query reads at full foreground.
    let searching = state.input().searching;
    let tone = if searching {
        fg_text()
    } else {
        crate::theme_tokens::mix(t().worktree_sidebar_foreground, sidebar_surface(), 63.0)
    };
    row()
        .button("nav.search", tr("shell.rail.search"))
        .size(Size::Grow(1.0), Size::Fixed(dense(32.0, 28.0)))
        .fill(if is_hovered(state, "nav.search") {
            fg_u8(22)
        } else {
            fg_u8(13)
        })
        .radius(RADIUS_MD)
        .padding(Edges::xy(8.0, 0.0))
        .align(Align::Center)
        .on_press(|s: &mut State| s.focus_search())
        .gap(8.0)
        .child(El::icon(icons::svg(AppIcon::Search), 16.0, tone))
        .child(fixed_label_medium(&text_label, FS_BODY, tone, 18.0))
        .then_if(state.input().searching, |row_el| {
            row_el.child(
                row()
                    .size(Size::Fixed(1.5), Size::Fixed(LINE_H_MICRO))
                    .fill(fg_text())
                    .radius(0.75),
            )
        })
        .then_if(!state.input().search.is_empty(), |row_el| {
            let hovered = is_hovered(state, "nav.search.clear");
            row_el.child(spacer()).child(
                row()
                    .button("nav.search.clear", tr("shell.rail.clear_search"))
                    .size(Size::Fixed(20.0), Size::Fixed(20.0))
                    .radius(RADIUS_SM)
                    .fill(if hovered {
                        fg_u8(22)
                    } else {
                        Color::TRANSPARENT
                    })
                    .center()
                    .on_press(|s: &mut State| s.clear_search())
                    .child(El::icon(
                        icons::svg(AppIcon::Close),
                        12.0,
                        if hovered { fg_text() } else { muted() },
                    )),
            )
        })
}

/// Original "Refraction L" mark rendered with Lumen rounded-rect primitives.
pub(in crate::view) fn lumen_mark(size: f32) -> El {
    let k = size / 30.0;
    let rect = |x: f32, y: f32, w: f32, h: f32, r: f32, color: Color| {
        row()
            .size(Size::Fixed(w * k), Size::Fixed(h * k))
            .radius(r * k)
            .fill(color)
            .absolute(x * k, y * k)
    };
    row()
        .size(Size::Fixed(size), Size::Fixed(size))
        .radius(7.27 * k)
        .fill(canvas())
        .clip()
        .child(rect(5.86, 11.01, 13.60, 13.60, 6.80, fg_u8(28)))
        .child(rect(6.09, 7.97, 4.22, 14.06, 2.11, fg_text()))
        .child(rect(6.09, 17.81, 12.19, 4.22, 2.11, muted()))
        .child(rect(6.09, 17.81, 4.22, 4.22, 2.11, fg_text()))
        .child(rect(20.23, 18.26, 3.09, 3.09, 0.70, fg_body()))
        .child(
            row()
                .size(Size::Fixed(29.30 * k), Size::Fixed(29.30 * k))
                .radius(7.0 * k)
                .border(fg_u8(58), (0.7 * k).max(0.7))
                .absolute(0.35 * k, 0.35 * k),
        )
        .child(rect(8.44, 1.45, 13.13, 0.9, 0.45, fg_u8(40)))
}

pub(in crate::view) fn session_row(
    state: &State,
    index: usize,
    session: &Session,
    width: f32,
) -> El {
    let selected = state.active_index() == index;
    let unread = session.unread && !selected;
    let title_budget = (width - 32.0 - if unread { 18.0 } else { 0.0 }).max(60.0);
    let title = fit_text(&session.title, FS_BODY, title_budget, selected);
    let row_key = format!("session.{index}");
    let hovered = is_hovered(state, &row_key);
    let mut row_el = row()
        .button(row_key, session.title.clone())
        .role("listitem")
        .checked(selected)
        .size(
            Size::Grow(1.0),
            Size::Fixed(if compact_density() { 32.0 } else { 38.0 }),
        )
        .radius(RADIUS_LG)
        .padding(Edges::xy(8.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .on_press(move |s: &mut State| s.select_session(index));
    // main.css:3272-3296 v2 card: active = worktree-sidebar-foreground 9% (dark) / 7.5% (light)
    // (capture ~#3c3c3c); hover = 5.5% (dark) / 4.5% (light), `.worktree-sidebar-card-hover`.
    let dark = t().dark;
    if selected {
        row_el = row_el.fill(fg_u8(if dark { 23 } else { 19 }));
    } else if hovered {
        row_el = row_el.fill(fg_u8(if dark { 14 } else { 11 }));
    }
    row_el = row_el.child(sized_label(
        title,
        FS_BODY,
        if selected || unread {
            fg_text()
        } else {
            fg_body()
        },
        19.0,
        if selected || unread {
            FontWeight::Medium
        } else {
            FontWeight::Regular
        },
        selected,
    ));
    if unread {
        row_el = row_el.child(spacer()).child(
            row()
                .size(Size::Fixed(6.0), Size::Fixed(6.0))
                .fill(t().chat_unread)
                .radius(3.0),
        );
    }
    row_el
}

pub(in crate::view) fn workspace_checkpoint_row(
    meta: &crate::state::WorkspaceMeta,
    width: f32,
) -> El {
    let status = if meta.status.is_empty() {
        "todo"
    } else {
        meta.status.as_str()
    };
    let color = match status {
        "completed" | "done" => green(),
        "in-progress" | "doing" => yellow(),
        "in-review" => cyan(),
        "todo" => dim(),
        _ => muted(),
    };
    let text = if meta.comment.is_empty() {
        status.to_owned()
    } else {
        fit_text(
            &tr_args(
                "shell.rail.checkpoint",
                &[
                    ("status", Arg::Str(status)),
                    ("comment", Arg::Str(&meta.comment)),
                ],
            ),
            FS_CAPTION,
            (width - 26.0).max(40.0),
            false,
        )
    };
    row()
        .key("workspace.checkpoint")
        .size(Size::Grow(1.0), Size::Fixed(24.0))
        .padding(Edges::xy(4.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .child(fixed_label(&text, FS_CAPTION, color, 16.0))
}
