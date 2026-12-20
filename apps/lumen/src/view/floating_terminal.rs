//! Floating terminal panel: a movable, resizable terminal window with a draggable title strip,
//! maximize/minimize controls and eight resize edges. Its shell lives in the state's
//! per-workspace floating session, so minimizing keeps it running.

use crate::icons::AppIcon;
use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::terminal::terminal_body_with;
use crate::view::text::text_width_px;
use crate::view::theme::{ALPHA_ROW_HOVER, ALPHA_SOFT, FS_SMALL, header_surface, muted, over, red};
use crate::view::widgets::{drop_shadow, icon_button, is_hovered, overlay_root, spacer};

const HEADER_H: f32 = 36.0;
const BODY_PAD: f32 = 0.0;
/// `rounded-lg` panel corner.
const PANEL_RADIUS: f32 = 10.0;
const EDGE_REACH: f32 = 8.0;
const CORNER_REACH: f32 = 12.0;

/// The floating terminal panel over the whole window, when open.
pub(in crate::view) fn floating_terminal_overlay(
    state: &State,
    width: f32,
    height: f32,
) -> Option<El> {
    if !state.floating_terminal_open() {
        return None;
    }
    let bounds = state.floating_terminal_bounds();
    let maximized = state.floating_terminal_maximized();
    let mut root = overlay_root(width, height);
    // `shadow-floating`: `0 4px 12px rgba(0,0,0,.16), 0 24px 64px rgba(0,0,0,.32)`.
    for (dy, blur, alpha) in [(24.0, 64.0, 0.32), (4.0, 12.0, 0.16)] {
        for layer in drop_shadow(
            bounds.left,
            bounds.top,
            bounds.width,
            bounds.height,
            PANEL_RADIUS,
            dy,
            blur,
            (
                if t().dark { alpha } else { alpha * 0.4 },
                if t().dark { alpha } else { alpha * 0.4 },
            ),
        ) {
            root = root.child(layer);
        }
    }
    let body_w = (bounds.width - 2.0 * BODY_PAD).max(160.0);
    let body_h = (bounds.height - HEADER_H - 2.0 * BODY_PAD).max(100.0);
    let header = floating_header(state, bounds.width);
    let terminal = terminal_body_with(
        state,
        body_w,
        body_h,
        true,
        "floating.",
        (bounds.left + BODY_PAD, bounds.top + HEADER_H + BODY_PAD),
    );
    let mut panel = col()
        .key("floating.panel")
        .role("dialog")
        .label(tr("terminal.floating_title"))
        .size(Size::Fixed(bounds.width), Size::Fixed(bounds.height))
        .absolute(bounds.left, bounds.top)
        .fill(crate::theme_tokens::terminal_bg())
        .border(
            over(t().floating_border, crate::theme_tokens::terminal_bg()),
            1.0,
        )
        .radius(PANEL_RADIUS)
        .clip()
        .child(header)
        .child(
            row()
                .size(
                    Size::Fixed(bounds.width),
                    Size::Fixed(body_h + 2.0 * BODY_PAD),
                )
                .padding(Edges::all(BODY_PAD))
                .align(Align::Start)
                .child(terminal),
        );
    if !maximized {
        panel = panel
            .child(resize_handle(
                "floating.resize.n",
                bounds.width - 2.0 * CORNER_REACH,
                EDGE_REACH,
                CORNER_REACH,
                0.0,
            ))
            .child(resize_handle(
                "floating.resize.s",
                bounds.width - 2.0 * CORNER_REACH,
                EDGE_REACH,
                CORNER_REACH,
                bounds.height - EDGE_REACH,
            ))
            .child(resize_handle(
                "floating.resize.w",
                EDGE_REACH,
                bounds.height - 2.0 * CORNER_REACH,
                0.0,
                CORNER_REACH,
            ))
            .child(resize_handle(
                "floating.resize.e",
                EDGE_REACH,
                bounds.height - 2.0 * CORNER_REACH,
                bounds.width - EDGE_REACH,
                CORNER_REACH,
            ))
            .child(resize_handle(
                "floating.resize.nw",
                CORNER_REACH,
                CORNER_REACH,
                0.0,
                0.0,
            ))
            .child(resize_handle(
                "floating.resize.ne",
                CORNER_REACH,
                CORNER_REACH,
                bounds.width - CORNER_REACH,
                0.0,
            ))
            .child(resize_handle(
                "floating.resize.sw",
                CORNER_REACH,
                CORNER_REACH,
                0.0,
                bounds.height - CORNER_REACH,
            ))
            .child(resize_handle(
                "floating.resize.se",
                CORNER_REACH,
                CORNER_REACH,
                bounds.width - CORNER_REACH,
                bounds.height - CORNER_REACH,
            ));
    }
    Some(root.child(panel))
}

fn resize_handle(key: &str, w: f32, h: f32, x: f32, y: f32) -> El {
    row()
        .key(key.to_owned())
        .role("separator")
        .label(tr("terminal.floating_resize"))
        .focusable(true)
        .size(Size::Fixed(w), Size::Fixed(h))
        .absolute(x, y)
        .fill(Color::TRANSPARENT)
}

/// The draggable top strip: the terminal tabs and the new-tab button on the left, maximize and
/// minimize on the right.
fn floating_header(state: &State, width: f32) -> El {
    let drag_key = "floating.drag";
    let tabs = state.terminal_tab_info();
    let maximized = state.floating_terminal_maximized();
    let maximize_label = if maximized {
        tr("terminal.floating_restore")
    } else {
        tr("terminal.floating_maximize")
    };
    // Window controls take 2 x 24 + padding; the rest is for the tabs and the plus button.
    let tab_budget = (width - 16.0 - 24.0 - 2.0 * 24.0 - 12.0).max(40.0);
    let gap = 4.0;
    let natural: Vec<f32> = tabs
        .iter()
        .map(|tab| (text_width_px(&tab.title, FS_SMALL, false) + 36.0).clamp(72.0, 180.0))
        .collect();
    let total: f32 = natural.iter().sum::<f32>() + gap * tabs.len().saturating_sub(1) as f32;
    let scale = if total > tab_budget {
        ((tab_budget - gap * tabs.len().saturating_sub(1) as f32)
            / natural.iter().sum::<f32>().max(1.0))
        .clamp(0.4, 1.0)
    } else {
        1.0
    };
    let mut strip = row()
        .key(drag_key.to_owned())
        .role("toolbar")
        .label(tr("terminal.floating_drag_aria"))
        .focusable(true)
        .size(Size::Grow(1.0), Size::Fixed(HEADER_H))
        .fill(header_surface(state))
        .padding(Edges::xy(8.0, 0.0))
        .gap(gap)
        .align(Align::Center)
        .on_press(|_: &mut State| {});
    for (index, tab) in tabs.iter().enumerate() {
        let w = (natural[index] * scale).floor().max(32.0);
        let key = format!("floating.tab.{index}");
        let hovered = is_hovered(state, &key);
        let label = crate::view::text::fit_text(&tab.title, FS_SMALL, (w - 20.0).max(12.0), false);
        let mut cell = row()
            .button(key, tab.title.clone())
            .size(Size::Fixed(w), Size::Fixed(28.0))
            .padding(Edges::xy(8.0, 0.0))
            .gap(6.0)
            .radius(6.0)
            .align(Align::Center)
            .fill(if tab.active {
                fg_u8(ALPHA_SOFT)
            } else if hovered {
                fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .on_press(move |s: &mut State| {
                s.focus_terminal();
                s.terminal_select_tab(index);
            });
        if tab.exited {
            cell = cell.child(
                row()
                    .size(Size::Fixed(6.0), Size::Fixed(6.0))
                    .radius(3.0)
                    .fill(red()),
            );
        }
        cell = cell.child(El::text(
            label,
            FS_SMALL,
            if tab.active { t().foreground } else { muted() },
        ));
        strip = strip.child(cell);
    }
    strip = strip.child(
        icon_button(
            state,
            AppIcon::Plus,
            "floating.new_tab",
            &tr("terminal.new_tab"),
            14.0,
            muted(),
        )
        .on_press(|s: &mut State| {
            s.focus_terminal();
            s.terminal_new_tab();
        }),
    );
    strip
        .child(spacer())
        .child(
            icon_button(
                state,
                AppIcon::Maximize,
                "floating.maximize",
                &maximize_label,
                14.0,
                muted(),
            )
            .on_press(|s: &mut State| s.toggle_floating_terminal_maximized()),
        )
        .child(
            icon_button(
                state,
                AppIcon::Minus,
                "floating.minimize",
                &tr("terminal.floating_minimize"),
                14.0,
                muted(),
            )
            .on_press(|s: &mut State| s.close_floating_terminal()),
        )
}
