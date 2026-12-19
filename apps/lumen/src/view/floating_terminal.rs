//! Floating terminal panel: a movable, resizable terminal window with a draggable title strip,
//! maximize/minimize controls and eight resize edges. Its shell lives in the state's
//! per-workspace floating session, so minimizing keeps it running.

use crate::icons::{self, AppIcon};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::terminal::terminal_body_with;
use crate::view::theme::{ALPHA_SOFT, FS_SMALL, header_surface, muted, over};
use crate::view::widgets::{drop_shadow, icon_button, is_hovered, overlay_root, spacer};

const HEADER_H: f32 = 36.0;
const BODY_PAD: f32 = 8.0;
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
    for layer in drop_shadow(
        bounds.left,
        bounds.top,
        bounds.width,
        bounds.height,
        8.0,
        16.0,
        48.0,
        (0.58, 0.28),
    ) {
        root = root.child(layer);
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
        .radius(8.0)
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

/// The draggable top strip: title, workspace name, maximize and minimize.
fn floating_header(state: &State, width: f32) -> El {
    let drag_key = "floating.drag";
    let drag_hovered = is_hovered(state, drag_key);
    let workspace = state
        .cwd()
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let title_budget = (width - 120.0).clamp(40.0, 220.0);
    let workspace_budget = (width - 260.0).clamp(0.0, 180.0);
    let mut strip = row()
        .key(drag_key.to_owned())
        .role("toolbar")
        .label(tr("terminal.floating_drag_aria"))
        .focusable(true)
        .size(Size::Grow(1.0), Size::Fixed(HEADER_H))
        .fill(if drag_hovered {
            fg_u8(ALPHA_SOFT)
        } else {
            header_surface(state)
        })
        .padding(Edges::xy(10.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .on_press(|_: &mut State| {})
        .child(El::icon(icons::svg(AppIcon::PanelTopLeft), 14.0, muted()))
        .child(
            El::text(tr("terminal.floating_title"), FS_SMALL, t().foreground)
                .medium()
                .size(Size::Fixed(title_budget.min(120.0)), Size::Fixed(16.0)),
        );
    if workspace_budget >= 30.0 && !workspace.is_empty() {
        strip = strip.child(
            El::text(
                crate::view::text::fit_text(&workspace, FS_SMALL, workspace_budget, false),
                FS_SMALL,
                muted(),
            )
            .size(Size::Fixed(workspace_budget), Size::Fixed(16.0)),
        );
    }
    strip = strip.child(spacer());
    let maximized = state.floating_terminal_maximized();
    let maximize_label = if maximized {
        tr("terminal.floating_restore")
    } else {
        tr("terminal.floating_maximize")
    };
    strip
        .child(
            icon_button(
                state,
                AppIcon::Maximize,
                "floating.maximize",
                &maximize_label,
                13.0,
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
                13.0,
                muted(),
            )
            .on_press(|s: &mut State| s.close_floating_terminal()),
        )
        .child(
            icon_button(
                state,
                AppIcon::Close,
                "floating.close",
                &tr("terminal.floating_close"),
                13.0,
                muted(),
            )
            .on_press(|s: &mut State| s.close_floating_terminal()),
        )
}
