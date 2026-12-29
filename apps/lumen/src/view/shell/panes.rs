//! Main card and its panes: the primary pane body, split group panes and the chat flow (transcript, approval, composer).

use crate::icons::{self, AppIcon};
use crate::state::{CenterTab, PickerKind};
use crate::tabs::TabKind;
use crate::theme_tokens::fg_u8;
use crate::theme_tokens::{SPACE_MD, SPACE_SM, SPACE_XL};
use crate::view::approval::{approval_card_height, approval_row};
use crate::view::chat::{transcript_column_for, transcript_row};
use crate::view::composer::{composer_row, composer_row_height};
use crate::view::forge_pages::pr_page;
use crate::view::i18n::tr;
use crate::view::mention_popup::mention_popup;
use crate::view::pickers::{composer_popover, picker_is_dialog, picker_row, picker_total_height};
use crate::view::prelude::*;
use crate::view::queue_panel::{queue_panel, queue_panel_height, turn_line, turn_line_height};
use crate::view::shell::chat_lane_width;
use crate::view::shell::dock::{dock_drop_overlay, dock_seam, place_dock_pane};
use crate::view::shell::editor_pane::{diff_pane, file_pane};
use crate::view::shell::header::app_header;
use crate::view::shell::tabs::group_tab_strip;
use crate::view::slash_popup::slash_popup;
use crate::view::terminal::{terminal_body, terminal_body_with};
use crate::view::theme::ICON_SM;
use crate::view::theme::{
    ALPHA_ROW_HOVER, FS_BODY, FS_CAPTION, canvas, center_surface, chat_canvas, dim, divider,
    frame_divider, header_surface, muted, over,
};
use crate::view::todo_panel::{todo_panel, todo_panel_height};
use crate::view::widgets::{hairline, spacer};
use crate::view::worker::worker_sheet_overlay;

pub(in crate::view) fn main_pane(
    state: &State,
    main_w: f32,
    height: f32,
    inspector_open: bool,
    origin_x: f32,
) -> El {
    let card_w = (main_w - if inspector_open { 0.0 } else { 6.0 }).max(320.0);
    let card_h = (height - crate::theme_tokens::APP_HEADER_H).max(220.0);
    // `.app-shell-frame[data-shell-card]` paints `--shell-frame` behind the card: the wedges outside
    // its rounded corners and the `--shell-card-inset` gap right of it are frame, not canvas.
    let card_right = if inspector_open { 0.0 } else { 6.0 };
    col()
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .fill(crate::view::glass::chrome(t().shell_frame))
        .child(app_header(state, main_w, origin_x))
        // Ends at the card's edge: the gutter right of it is frame.
        .child(
            hairline(over(t().sidebar_border, header_surface(state)), 1.0)
                .size(Size::Fixed(card_w), Size::Fixed(1.0)),
        )
        .child(
            row()
                .size(Size::Fixed(main_w), Size::Fixed(card_h))
                .align(Align::Start)
                .child(main_card(state, card_w, card_h, inspector_open))
                // The card's border redrawn above its panes, rounded at the bottom corners
                // (`[data-shell-card-below-header]::after`): lifted 1px so its top edge is clipped,
                // and 2px wider while the inspector connects so its right edge is clipped too.
                .child(
                    col()
                        .size(Size::Fixed(card_w), Size::Fixed(card_h))
                        .absolute(0.0, 0.0)
                        .clip()
                        .child(
                            row()
                                .size(
                                    Size::Fixed(card_w + if inspector_open { 2.0 } else { 0.0 }),
                                    Size::Fixed(card_h + 1.0),
                                )
                                .absolute(0.0, -1.0)
                                .border(frame_divider(), 1.0)
                                .radius_corners([
                                    0.0,
                                    0.0,
                                    if inspector_open {
                                        0.0
                                    } else {
                                        crate::theme_tokens::SHELL_CARD_RADIUS
                                    },
                                    crate::theme_tokens::SHELL_CARD_RADIUS,
                                ]),
                        ),
                ),
        )
        // The shell card runs up through the tab strip (x=320, y=0..36): its left
        // border (and right one while no inspector connects) curves into the card's rounded top
        // corners, `border-top: none`. A bordered rim taller than the strip, clipped to it and lifted
        // 1px so its own top edge is cut off, draws exactly that.
        .child(
            col()
                .size(
                    Size::Fixed(main_w),
                    Size::Fixed(crate::theme_tokens::APP_HEADER_H),
                )
                .absolute(0.0, 0.0)
                .clip()
                .child(
                    row()
                        .size(
                            Size::Fixed(
                                main_w - card_right + if inspector_open { 10.0 } else { 0.0 },
                            ),
                            Size::Fixed(crate::theme_tokens::APP_HEADER_H + 24.0),
                        )
                        .absolute(0.0, -2.0)
                        .border(frame_divider(), 1.0)
                        .radius_corners([
                            crate::theme_tokens::SHELL_CARD_RADIUS,
                            if inspector_open {
                                0.0
                            } else {
                                crate::theme_tokens::SHELL_CARD_RADIUS
                            },
                            0.0,
                            0.0,
                        ]),
                ),
        )
}

pub(in crate::view) fn main_card(
    state: &State,
    card_w: f32,
    card_h: f32,
    inspector_open: bool,
) -> El {
    let body_h = card_h.max(180.0);
    let geometry = state.dock_geometry_local(card_w, body_h);
    let mut card = col()
        .size(Size::Fixed(card_w), Size::Fixed(card_h))
        .fill(center_surface(state))
        .border(frame_divider(), 1.0)
        // The card's top edge is the tab strip above it (square here); `data-shell-card-right-connected`
        // drops the right corners where the inspector's seam meets it.
        .radius_corners([
            0.0,
            0.0,
            if inspector_open {
                0.0
            } else {
                crate::theme_tokens::SHELL_CARD_RADIUS
            },
            crate::theme_tokens::SHELL_CARD_RADIUS,
        ])
        .clip_rounded();
    let mut body = col().size(Size::Fixed(card_w), Size::Fixed(body_h)).clip();
    for (group, rect) in &geometry.groups {
        let pane = if *group == crate::dock::PRIMARY_GROUP {
            primary_pane_body(state, rect.w, rect.h, (rect.x, rect.y))
        } else if let Some(model) = state.dock().group(*group) {
            group_pane(state, *group, model, rect.w, rect.h, (rect.x, rect.y))
        } else {
            col().size(Size::Fixed(rect.w), Size::Fixed(rect.h))
        };
        body = body.child(place_dock_pane(
            pane,
            rect,
            (card_w, body_h),
            inspector_open,
        ));
    }
    for seam in &geometry.seams {
        body = body.child(dock_seam(state, seam));
    }
    let drag = state.tab_drag();
    if drag.dragging.is_some()
        && let Some(zone) = drag.zone
        && let Some(overlay) = dock_drop_overlay(&geometry, zone)
    {
        body = body.child(overlay);
    }
    card = card.child(body);
    // The pane body paints over the card's own border: `main_pane()` redraws it above the panes.
    if inspector_open {
        // main.css:1872 `data-shell-card-right-connected`: no right border where the card meets
        // the right sidebar's own seam.
        card = card.child(
            col()
                .size(Size::Fixed(1.0), Size::Fixed(card_h))
                .fill(center_surface(state))
                .absolute(card_w - 1.0, 0.0),
        );
    }
    if t().dark && state.panels().center_tab != CenterTab::Terminal {
        // A 1px #0a0a0a (--background) line separates the tab-strip border (y=35)
        // from the pane card, painted over the card's first row. A terminal pane paints its
        // own surface straight up to the strip border.
        card = card.child(
            row()
                .size(Size::Fixed(card_w - 2.0), Size::Fixed(1.0))
                .fill(t().background)
                .absolute(1.0, 0.0),
        );
    }
    if state.panels().worker_sheet.is_some() {
        card = card.child(worker_sheet_overlay(state, card_w, card_h, body_h));
    }
    card
}

/// Whether the chat transcript and composer are what the window shows.
pub(in crate::view) fn chat_on_screen(state: &State) -> bool {
    state.panels().center_tab == CenterTab::Chat
        && state.page().is_none()
        && !state.settings_fullscreen()
        && !state.page_fullscreen()
}

/// Height of what sits under the transcript (approval card, todo and queue trays, composer) in a
/// chat pane `pane_w` x `pane_h`.
pub(in crate::view) fn chat_bottom_reserve(state: &State, pane_w: f32, pane_h: f32) -> f32 {
    let lane_w = chat_lane_width(pane_w);
    approval_card_height(state, lane_w, pane_h)
        + composer_row_height(state, lane_w, pane_h)
        + todo_panel_height(state)
        + queue_panel_height(state)
        + turn_line_height(state)
}

pub(in crate::view) fn primary_pane_body(
    state: &State,
    pane_w: f32,
    pane_h: f32,
    pane_pos: (f32, f32),
) -> El {
    let chat = state.panels().center_tab == CenterTab::Chat;
    let lane_w = chat_lane_width(pane_w);
    let approval_h = if chat {
        approval_card_height(state, lane_w, pane_h)
    } else {
        0.0
    };
    let composer_h = if chat {
        composer_row_height(state, lane_w, pane_h)
    } else {
        0.0
    };
    let raw_picker_h =
        if chat && state.picker().kind != PickerKind::None && !picker_is_dialog(state) {
            picker_total_height(state, lane_w, pane_h)
        } else {
            0.0
        };
    // The picker floats over the transcript. A tall pane keeps 160px of it in view; a short one
    // gives the picker what it has above the composer, so the panel never covers the composer.
    let above_composer = (pane_h - approval_h - composer_h).max(0.0);
    let max_picker_h = (above_composer - 160.0).max(above_composer.min(300.0));
    let picker_h = raw_picker_h.min(max_picker_h);
    match state.panels().center_tab {
        CenterTab::Chat => chat_flow(
            state, pane_w, pane_h, lane_w, picker_h, approval_h, pane_pos,
        ),
        CenterTab::Terminal => {
            let widths = state.layout_widths();
            let menu = crate::view::app_menu::menu_bar_height(state);
            terminal_body(
                state,
                pane_w,
                pane_h,
                (
                    widths.rail + widths.sidebar + pane_pos.0,
                    menu + crate::theme_tokens::APP_HEADER_H + pane_pos.1,
                ),
            )
        }
        CenterTab::PullRequest => pr_page(state, pane_w, pane_h, ""),
        CenterTab::Editor => file_pane(
            state,
            crate::dock::PRIMARY_GROUP,
            state.tabs().active.editor_path().unwrap_or_default(),
            (pane_w, pane_h),
            pane_origin(state, pane_pos),
        ),
        CenterTab::Diff => diff_pane(state, pane_w, pane_h),
        // The browser panel is an overlay over this pane.
        // Settings, Inbox and Tasks are pages: the window shows them instead of this pane.
        CenterTab::Browser | CenterTab::Settings | CenterTab::Inbox | CenterTab::Tasks => col()
            .size(Size::Fixed(pane_w), Size::Fixed(pane_h))
            .fill(canvas()),
    }
}

/// Window position of the top-left corner of a pane placed at `pane_pos` in the shell card.
fn pane_origin(state: &State, pane_pos: (f32, f32)) -> (f32, f32) {
    let widths = state.layout_widths();
    let menu = crate::view::app_menu::menu_bar_height(state);
    (
        widths.rail + widths.sidebar + pane_pos.0,
        menu + crate::theme_tokens::APP_HEADER_H + pane_pos.1,
    )
}

pub(in crate::view) fn group_pane(
    state: &State,
    group_id: u32,
    model: &crate::tabs::TabModel,
    pane_w: f32,
    pane_h: f32,
    pane_pos: (f32, f32),
) -> El {
    let active = model.active.clone();
    let active_surface = match &active {
        TabKind::Session(_) => chat_canvas(),
        TabKind::Terminal => crate::theme_tokens::terminal_bg(),
        TabKind::Settings
        | TabKind::Inbox
        | TabKind::Tasks
        | TabKind::PullRequest
        | TabKind::Editor(_)
        | TabKind::Diff
        | TabKind::Browser => canvas(),
    };
    // Strip uses the tab-group canvas; only the terminal body paints terminal_background.
    let strip_base = match &active {
        TabKind::Terminal => canvas(),
        _ => active_surface,
    };
    let mut pane = col()
        .size(Size::Fixed(pane_w), Size::Fixed(pane_h))
        .fill(active_surface)
        .clip();
    if state.tab_drag().zone == Some(crate::dock::DockDropZone::Center(group_id)) {
        pane = pane.border(t().primary, 2.0);
    }
    let edge = if state.pane_focused(group_id) {
        t().primary
    } else {
        t().sidebar_border
    };
    pane = pane
        .child(group_tab_strip(state, group_id, pane_w, model, strip_base))
        .child(hairline(edge, 1.0));
    let body_h = (pane_h - crate::theme_tokens::TAB_STRIP_H).max(40.0);
    let pane_prefix = format!("dock.{group_id}.");
    let body = if model.tabs.is_empty() {
        row()
            .size(Size::Fixed(pane_w), Size::Fixed(body_h))
            .center()
            .child(El::text(tr("shell.panes.empty"), FS_BODY, muted()))
    } else {
        match active {
            TabKind::Terminal => {
                let inner_w = (pane_w - 16.0).max(120.0);
                row()
                    .size(Size::Fixed(pane_w), Size::Fixed(body_h))
                    .padding(Edges::xy(SPACE_MD, SPACE_MD))
                    .child(terminal_body_with(
                        state,
                        inner_w,
                        (body_h - 16.0).max(100.0),
                        true,
                        &pane_prefix,
                        {
                            // Window position of the card: dock pane + tab strip (its hairline
                            // included) + the 8px pane padding.
                            let widths = state.layout_widths();
                            let menu = crate::view::app_menu::menu_bar_height(state);
                            (
                                widths.rail + widths.sidebar + pane_pos.0 + 8.0,
                                menu + crate::theme_tokens::APP_HEADER_H
                                    + pane_pos.1
                                    + crate::theme_tokens::TAB_STRIP_H
                                    + 8.0,
                            )
                        },
                    ))
            }
            TabKind::PullRequest => pr_page(state, pane_w, body_h, &pane_prefix),
            TabKind::Editor(path) => {
                let (x, y) = pane_origin(state, pane_pos);
                file_pane(
                    state,
                    group_id,
                    &path,
                    (pane_w, body_h),
                    (x, y + crate::theme_tokens::TAB_STRIP_H),
                )
            }
            TabKind::Diff => diff_pane(state, pane_w, body_h),
            // The browser panel is an overlay over this pane; destinations are never tabs.
            TabKind::Browser | TabKind::Settings | TabKind::Inbox | TabKind::Tasks => col()
                .size(Size::Fixed(pane_w), Size::Fixed(body_h))
                .fill(canvas()),
            TabKind::Session(id) => group_session_body(state, group_id, &id, pane_w, body_h),
        }
    };
    pane.child(body)
}

pub(in crate::view) fn group_session_body(
    state: &State,
    group_id: u32,
    session_id: &str,
    pane_w: f32,
    height: f32,
) -> El {
    let Some((session_index, session)) = state
        .sessions()
        .iter()
        .enumerate()
        .find(|(_, session)| session.id == session_id)
    else {
        return row()
            .size(Size::Fixed(pane_w), Size::Fixed(height))
            .center()
            .child(El::text(
                tr("shell.panes.session_missing"),
                FS_BODY,
                muted(),
            ));
    };
    let lane_w = chat_lane_width(pane_w);
    let transcript_key = format!("chat.transcript.dock.{group_id}");
    let banner_h = 28.0_f32;
    let transcript_h = (height - banner_h - 1.0).max(80.0);
    let banner = row()
        .key(format!("chat.readonly.dock.{group_id}"))
        .size(Size::Grow(1.0), Size::Fixed(banner_h))
        .fill(fg_u8(ALPHA_ROW_HOVER))
        .padding(Edges::xy(SPACE_XL, 0.0))
        .gap(SPACE_SM)
        .align(Align::Center)
        .child(El::icon(icons::svg(AppIcon::MessageSquare), ICON_SM, dim()))
        .child(
            El::text(tr("shell.panes.readonly"), FS_CAPTION, muted())
                .fit_content()
                .height(Size::Fixed(16.0)),
        );
    col()
        .key(format!("chat.flow.dock.{group_id}"))
        .role("group")
        .label(tr("shell.panes.chat_readonly"))
        .size(Size::Fixed(pane_w), Size::Fixed(height))
        .fill(chat_canvas())
        .child(banner)
        .child(hairline(divider(), 1.0))
        .child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(transcript_h))
                .align(Align::Start)
                .child(spacer())
                .child(transcript_column_for(
                    state,
                    session,
                    session_index,
                    lane_w,
                    transcript_h,
                    None,
                    &transcript_key,
                ))
                .child(spacer()),
        )
}

pub(in crate::view) fn chat_flow(
    state: &State,
    pane_w: f32,
    body_h: f32,
    chat_w: f32,
    picker_h: f32,
    approval_h: f32,
    pane_pos: (f32, f32),
) -> El {
    let composer_h = composer_row_height(state, chat_w, body_h);
    let queue_h = queue_panel_height(state);
    let todo_h = todo_panel_height(state) + queue_h;
    let working_h = turn_line_height(state);
    // A card waiting for an answer may take the transcript's room: the composer and its footer
    // must stay inside a short window.
    let transcript_min = if approval_h > 0.0 { 0.0 } else { 120.0 };
    let transcript_h = (body_h - approval_h - composer_h - todo_h - working_h).max(transcript_min);
    let mut flow = col()
        .key("chat.flow")
        .role("group")
        .label(tr("shell.panes.chat"))
        // Screen readers page the transcript: rows outside the window are not built.
        .access(lumen_framework::AccessInfo::default().with_paged_scroll())
        .size(Size::Fixed(pane_w), Size::Fixed(body_h))
        .fill(chat_canvas())
        .on_press(|s: &mut State| s.focus_composer());
    flow = flow.child(transcript_row(
        state,
        pane_w,
        chat_w,
        transcript_h,
        pane_pos,
    ));
    if approval_h > 0.0 {
        flow = flow.child(approval_row(state, chat_w, approval_h, body_h));
    }
    if todo_h > queue_h {
        flow = flow.child(todo_panel(state, chat_w));
    }
    if queue_h > 0.0 {
        flow = flow.child(queue_panel(state, chat_w));
    }
    if working_h > 0.0 {
        flow = flow.child(
            row()
                .size(Size::Grow(1.0), Size::Fixed(working_h))
                .justify(Justify::Center)
                .child(turn_line(state, chat_w)),
        );
    }
    if composer_h > 0.0 {
        flow = flow.child(composer_row(state, chat_w, body_h));
    }
    if let Some(menu) =
        crate::view::composer_chrome::usage_menu_popup(state, chat_w, pane_w, body_h, composer_h)
    {
        flow = flow.child(menu);
    }
    if state.picker().kind == PickerKind::None
        && let Some(popup) = slash_popup(
            state, chat_w, pane_w, body_h, composer_h, todo_h, approval_h,
        )
    {
        flow = flow.child(popup);
    } else if state.picker().kind == PickerKind::None
        && let Some(popup) = mention_popup(
            state, chat_w, pane_w, body_h, composer_h, todo_h, approval_h,
        )
    {
        flow = flow.child(popup);
    }
    if let Some(popover) = composer_popover(state, chat_w, pane_w, body_h, composer_h) {
        flow = flow.child(popover);
    }
    if state.picker().kind != PickerKind::None && picker_h > 0.0 {
        let above = (body_h - composer_h - approval_h - todo_h).max(0.0);
        let picker_h = picker_h.min(above);
        let picker_y = above - picker_h;
        flow = flow.child(
            picker_row(state, chat_w, pane_w, picker_h)
                .absolute(0.0, picker_y)
                .layer(1),
        );
    }
    flow
}
