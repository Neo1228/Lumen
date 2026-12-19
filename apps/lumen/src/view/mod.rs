//! Lumen visual layer. Built entirely from Lumen retained elements.
//!
//! Layout: translucent left rail (agent/task status + sessions), center chat
//! column, translucent right inspector (workspace files or file viewer).

use lumen_framework::Cx;

use self::browser::browser_overlay;
use self::context_menu::context_menu_overlay;
use self::i18n::tr;
use self::inspector::inspector;
use self::overlays::tooltip_overlay;
use self::pickers::picker_dialog_overlay;
use self::prelude::*;
use self::shell::left_column;
use self::shell::panes::main_pane;
use self::shell::status::status_row;
use self::shell::window_controls::{traffic_lights, window_controls};
use self::theme::{STATUS_H, bg};
use self::widgets::is_hovered;

pub(crate) mod about_dialog;
pub(crate) mod access;
mod agents_catalog;
mod app_menu;
mod approval;
mod artifacts;
mod browser;
mod chat;
mod composer;
mod context_menu;
mod field;
mod forge_checks;
mod forge_pages;
mod glass;
mod history;
mod i18n;
mod inbox;
mod inspector;
mod onboarding;
mod overlays;
mod page;
mod pages;
mod pickers;
mod prelude;
mod settings;
mod shell;
mod skills;
mod slash_popup;
mod stats;
mod terminal;
mod text;
mod theme;
mod toasts;
mod todo_panel;
mod tour;
mod widgets;
mod worker;

pub(crate) fn view(state: &State, _cx: &mut Cx<State>) -> El {
    crate::theme_tokens::set_dark(state.theme_is_dark());
    crate::theme_tokens::set_custom_theme(state.active_theme());
    crate::theme_tokens::set_density(state.settings_ui().prefs().is_compact());
    crate::theme_tokens::set_terminal_colors(state.terminal_colors());
    i18n::set_lang(state.lang());
    glass::set_active(state.window_glass_active());
    let width = state.panels().viewport.0.max(1.0);
    let height = state.panels().viewport.1.max(1.0);
    let widths = state.layout_widths();
    // The transcript re-reports its text lines below when a chat is on screen.
    state.report_selectable_lines(Vec::new());
    state.clear_field_boxes();
    // A terminal on screen reports its grid again below.
    state.report_terminal_grid(None);
    let menu_h = app_menu::menu_bar_height(state);
    let mut root = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(glass::root(bg()));
    if menu_h > 0.0 {
        root = root.child(app_menu::menu_bar(state, width));
    }

    // Shell: rail/list and the pane card end above a full-width 24px status bar.
    let content_h = (height - STATUS_H - menu_h).max(200.0);
    let mut top = row().size(Size::Fixed(width), Size::Fixed(content_h));
    top = top.child(left_column(state, widths, content_h));
    top = top.child(main_pane(
        state,
        widths.main,
        content_h,
        widths.inspector > 0.0,
    ));
    if widths.inspector > 0.0 {
        top = top.child(inspector(state, widths.inspector, content_h));
    }
    root = root.child(top).child(status_row(state, width));

    root = root.child(if cfg!(target_os = "macos") {
        traffic_lights(state)
    } else {
        window_controls(state, width)
    });

    // Resize seams sit above the panes so the pointer can grab them.
    if widths.sidebar > 0.0 {
        let seam_x = widths.rail + widths.sidebar - 3.0;
        root = root.child(resize_seam(
            "resize.left",
            seam_x,
            0.0,
            6.0,
            height,
            is_hovered(state, "resize.left")
                || state.input().drag == Some(crate::state::DragKind::LeftSidebar),
        ));
    }
    if widths.inspector > 0.0 {
        let seam_x = width - widths.inspector - 3.0;
        root = root.child(resize_seam(
            "resize.right",
            seam_x,
            0.0,
            6.0,
            height,
            is_hovered(state, "resize.right")
                || state.input().drag == Some(crate::state::DragKind::RightSidebar),
        ));
    }
    if let Some(overlay) = shell::pet::pet_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = browser_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = pages::page_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = toasts::toast_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = picker_dialog_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = shell::dialogs::nav_dialog_overlay(state, width, height)
        .or_else(|| shell::popovers::nav_popover_overlay(state, width, height))
    {
        root = root.child(overlay);
    }
    if let Some(overlay) = agents_catalog::agents_catalog_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = settings::select::settings_select_overlay(state) {
        root = root.child(overlay);
    }
    if let Some(overlay) = context_menu_overlay(state) {
        root = root.child(overlay);
    }
    if let Some(overlay) = onboarding::onboarding_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = onboarding::crash_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = tour::tour_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = about_dialog::about_dialog_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = app_menu::app_menu_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(tip) = tooltip_overlay(state, width, height) {
        root = root.child(tip);
    }
    root
}

fn resize_seam(key: &str, x: f32, y: f32, w: f32, h: f32, active: bool) -> El {
    let label = match key {
        "resize.left" => tr("shell.resize_sidebar"),
        "resize.right" => tr("shell.resize_inspector"),
        _ => tr("shell.resize_pane"),
    };
    let mut seam = col()
        .key(key)
        .role("separator")
        .label(label)
        .focusable(true)
        .size(Size::Fixed(w), Size::Fixed(h))
        .absolute(x, y)
        .align(Align::Center)
        .on_press({
            let key_owned = key.to_owned();
            move |s: &mut State| s.focus_resize_seam(&key_owned)
        });
    if active {
        seam = seam.child(
            row()
                .size(Size::Fixed(1.0), Size::Fixed(h))
                .fill(t().split_divider_hover),
        );
    }
    seam
}

#[cfg(test)]
mod tests;
