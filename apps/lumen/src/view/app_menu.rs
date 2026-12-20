//! In-window menu bar, dropdown and Open Recent submenu.
//!
//! The app paints its own bar where there is no system menu bar (Windows, Linux) or the setting
//! asks for it; on macOS the same rows also feed the native `NSMenu` (`State::native_menu`). Rows
//! come from `State::app_menu_items`; shortcuts come from the keymap table and every row runs the
//! same state action as its chord or palette row.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{AppMenuId, AppMenuItem};
use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{
    FS_BODY, FS_CAPTION, FS_SMALL, MENU_SCRIM_ALPHA, RADIUS_MD, dim, edges, fg_body, fg_text,
    frame_divider, sidebar_surface,
};
use crate::view::widgets::{fixed_label, is_hovered, overlay_root, popover_surface};
use lumen_framework::AccessInfo;

/// Height of the menu bar band above the 36px header.
pub(in crate::view) const MENU_BAR_H: f32 = lumen_core::layout::MENU_BAR_H;
const BAR_H: f32 = 25.0;
const TITLE_H: f32 = 22.0;
const TITLE_PAD_X: f32 = 8.0;
const BAR_GAP: f32 = 1.0;
const ROW_H: f32 = 26.0;
const SEP_H: f32 = 13.0;
const PANEL_PAD: f32 = 8.0;
const MENU_W: f32 = 248.0;
const SUB_W: f32 = 300.0;

fn bar_padding() -> (f32, f32) {
    if cfg!(target_os = "macos") {
        (80.0, 8.0)
    } else {
        (8.0, crate::view::theme::WINDOW_CONTROLS_W)
    }
}

/// Left edge and width of every top-level title in the bar.
fn title_geometry() -> Vec<(AppMenuId, f32, f32)> {
    let (left, _right) = bar_padding();
    let mut x = left;
    let mut out = Vec::with_capacity(AppMenuId::ALL.len());
    for id in AppMenuId::ALL {
        let width = (text_width_px(id.title(), FS_SMALL, false) + TITLE_PAD_X * 2.0).ceil();
        out.push((id, x, width));
        x += width + BAR_GAP;
    }
    out
}

fn title_key(id: AppMenuId) -> String {
    format!("appmenu.title.{}", id.slug())
}

/// Height the window menu bar takes above the shell (0 when hidden).
pub(in crate::view) fn menu_bar_height(state: &State) -> f32 {
    if state.menu_bar_visible() {
        MENU_BAR_H
    } else {
        0.0
    }
}

/// The menu bar row (without the dropdown).
pub(in crate::view) fn menu_bar(state: &State, width: f32) -> El {
    let open = state.app_menu_open();
    let (left, right) = bar_padding();
    let mut bar = row()
        .key("appmenu.bar")
        .role("menubar")
        .label(tr("appmenu.application"))
        .size(Size::Fixed(width), Size::Fixed(BAR_H))
        .fill(crate::view::glass::chrome(sidebar_surface()))
        .padding(edges(left, 0.0, right, 0.0))
        .gap(BAR_GAP)
        .align(Align::Center);
    for (id, _x, w) in title_geometry() {
        let active = open == Some(id);
        let key = title_key(id);
        let hovered = is_hovered(state, &key) || active;
        let mut item = row()
            .key(key)
            .role("menuitem")
            .label(tr_args("appmenu.menu", &[("title", Arg::Str(id.title()))]))
            .access(AccessInfo::default().with_expanded(active))
            .focusable(true)
            .size(Size::Fixed(w), Size::Fixed(TITLE_H))
            .radius(5.0)
            .center()
            .fill(if active {
                fg_u8(30)
            } else if hovered {
                fg_u8(16)
            } else {
                Color::TRANSPARENT
            })
            .on_press(move |s: &mut State| s.toggle_app_menu_title(id));
        if active {
            item = item.child(
                El::text(id.title(), FS_SMALL, fg_text())
                    .medium()
                    .size(Size::Fixed(w - TITLE_PAD_X), Size::Fixed(16.0)),
            );
        } else {
            item = item.child(fixed_label(id.title(), FS_SMALL, fg_body(), 16.0));
        }
        bar = bar.child(item);
    }
    col()
        .size(Size::Fixed(width), Size::Fixed(MENU_BAR_H))
        .fill(crate::view::glass::chrome(sidebar_surface()))
        .child(bar)
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(MENU_BAR_H - BAR_H))
                .fill(frame_divider()),
        )
}

fn panel_height(items: &[AppMenuItem]) -> f32 {
    let separators = items.iter().filter(|item| item.separator_before).count() as f32;
    2.0 * PANEL_PAD + items.len() as f32 * ROW_H + separators * SEP_H
}

fn row_offset(items: &[AppMenuItem], index: usize) -> f32 {
    items.iter().take(index + 1).fold(PANEL_PAD, |top, item| {
        top + if item.separator_before { SEP_H } else { 0.0 }
    }) + index as f32 * ROW_H
}

/// Dropdown of the open menu and its Open Recent submenu, above the shell.
pub(in crate::view) fn app_menu_overlay(state: &State, width: f32, height: f32) -> Option<El> {
    let open = state.app_menu_open()?;
    let items = state.app_menu_items(open);
    let panel_w = MENU_W.min(width - 12.0);
    let (title_x, _title_w) = title_geometry()
        .into_iter()
        .find(|(id, _, _)| *id == open)
        .map(|(_, x, w)| (x, w))
        .unwrap_or((6.0, 0.0));
    let left = title_x.min((width - panel_w - 6.0).max(6.0)).max(6.0);
    let top = MENU_BAR_H;
    let mut wrapper = overlay_root(width, height);
    let scrim_h = (height - MENU_BAR_H).max(0.0);
    wrapper = wrapper.child(
        row()
            .key("appmenu.scrim")
            .role("button")
            .label(tr("appmenu.close"))
            .size(Size::Fixed(width), Size::Fixed(scrim_h))
            .absolute(0.0, MENU_BAR_H)
            .fill(Color::rgba(0, 0, 0, MENU_SCRIM_ALPHA))
            .on_press(|s: &mut State| s.close_app_menu()),
    );
    let active_root = state.app_menu_active();
    let submenu_open = state.app_menu_submenu_open();
    let panel = menu_panel(
        state,
        &items,
        &format!("appmenu.panel.{}", open.slug()),
        &tr_args("appmenu.menu", &[("title", Arg::Str(open.title()))]),
        panel_w,
        None,
        active_root,
        submenu_open,
    );
    wrapper = wrapper.child(panel.absolute(left, top));
    if submenu_open
        && let Some(root_index) = active_root
        && let Some(parent) = items.get(root_index)
        && !parent.children.is_empty()
    {
        let sub_w = SUB_W.min(width - 12.0);
        let sub_left = (left + panel_w - 2.0)
            .min((width - sub_w - 6.0).max(6.0))
            .max(6.0);
        let wanted_top = top + row_offset(&items, root_index);
        let sub_h = panel_height(&parent.children);
        let sub_top = wanted_top
            .min((height - sub_h - 6.0).max(MENU_BAR_H))
            .max(MENU_BAR_H);
        let sub_active = state.app_menu_sub_active();
        let sub = menu_panel(
            state,
            &parent.children,
            "appmenu.subpanel",
            &tr_args("appmenu.submenu", &[("title", Arg::Str(&parent.label))]),
            sub_w,
            Some(root_index),
            sub_active,
            false,
        );
        wrapper = wrapper.child(sub.absolute(sub_left, sub_top));
    }
    Some(wrapper)
}

#[allow(
    clippy::too_many_arguments,
    reason = "one row builder shared by the root menu and the submenu"
)]
fn menu_panel(
    state: &State,
    items: &[AppMenuItem],
    key: &str,
    label: &str,
    width: f32,
    root_index: Option<usize>,
    active: Option<usize>,
    has_open_submenu: bool,
) -> El {
    let mut panel = popover_surface(key)
        .role("menu")
        .label(label.to_owned())
        .size(Size::Fixed(width), Size::Fixed(panel_height(items)));
    for (index, item) in items.iter().enumerate() {
        if item.separator_before {
            panel = panel.child(separator());
        }
        panel = panel.child(menu_row(
            state,
            item,
            index,
            root_index,
            width,
            active,
            has_open_submenu,
        ));
    }
    panel
}

fn separator() -> El {
    let line = if t().dark {
        Color::rgba(255, 255, 255, 25)
    } else {
        Color::rgba(0, 0, 0, 18)
    };
    col()
        .size(Size::Grow(1.0), Size::Fixed(SEP_H))
        .padding(Edges::xy(0.0, 6.0))
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)).fill(line))
}

fn menu_row(
    state: &State,
    item: &AppMenuItem,
    index: usize,
    root_index: Option<usize>,
    panel_w: f32,
    active: Option<usize>,
    has_open_submenu: bool,
) -> El {
    let highlighted = item.enabled && (active == Some(index) || is_hovered(state, &item.key));
    let base = if item.enabled {
        t().popover_foreground
    } else {
        Color::rgba(
            t().popover_foreground.r,
            t().popover_foreground.g,
            t().popover_foreground.b,
            104,
        )
    };
    let shortcut_text = if item.checked {
        "\u{2713}".to_owned()
    } else {
        item.shortcut.clone()
    };
    let shortcut_w = if shortcut_text.is_empty() {
        0.0
    } else {
        text_width_px(&shortcut_text, FS_CAPTION, false) + 1.0
    };
    let chevron_w = if item.submenu { 22.0 } else { 0.0 };
    let label_w = (panel_w - 2.0 * PANEL_PAD - 20.0 - shortcut_w - chevron_w - 8.0).max(40.0);
    let shown = fit_text(&item.label, FS_BODY, label_w, false);
    let path: Vec<usize> = match root_index {
        Some(root) => vec![root, index],
        None => vec![index],
    };
    let mut row_el = row()
        .key(item.key.clone())
        .role("menuitem")
        .label(item.label.clone())
        .access({
            let info = AccessInfo::default().with_disabled(!item.enabled);
            if item.submenu {
                info.with_expanded(has_open_submenu && active == Some(index))
            } else {
                info
            }
        })
        .focusable(item.enabled && active.is_none_or(|current| current == index))
        .size(Size::Grow(1.0), Size::Fixed(ROW_H))
        .radius(RADIUS_MD)
        .padding(Edges::xy(10.0, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .child(El::text(shown, FS_BODY, base).size(Size::Grow(1.0), Size::Fixed(18.0)));
    if !shortcut_text.is_empty() {
        row_el = row_el.child(
            El::text(shortcut_text.clone(), FS_CAPTION, dim())
                .size(Size::Fixed(shortcut_w.ceil()), Size::Fixed(16.0)),
        );
    }
    if item.submenu {
        row_el = row_el.child(El::icon(icons::svg(AppIcon::ChevronRight), 14.0, base));
    }
    if item.enabled {
        let path_owned = path.clone();
        row_el = row_el.on_press(move |s: &mut State| s.app_menu_click(&path_owned));
    }
    if highlighted {
        row_el = row_el.fill(if t().dark {
            fg_u8(36)
        } else {
            Color::rgba(0, 0, 0, 20)
        });
    }
    row_el
}
