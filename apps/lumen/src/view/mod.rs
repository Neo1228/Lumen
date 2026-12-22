//! Lumen visual layer. Built entirely from Lumen retained elements.
//!
//! Layout: translucent left rail (agent/task status + sessions), center chat
//! column, translucent right inspector (workspace files or file viewer).

use crate::view::theme::RADIUS_LG;
use crate::view::widgets::press::Pressable;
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
use self::tasks_page::tasks_page;
use self::text::fit_text;
use self::theme::{FS_BODY, FS_SMALL, RADIUS_MD, fg_text, muted};
use self::theme::{bg, canvas};
use self::widgets::{fixed_label, fixed_label_medium, is_hovered};

mod a11y_i18n_parts;
pub(crate) mod about_dialog;
pub(crate) mod access;
mod agent_cards;
mod agents_catalog;
mod app_glyphs;
mod app_menu;
mod approval;
mod approval_context;
mod approval_reply;
mod artifacts;
mod automations;
mod bot_avatar;
mod bots_templates;
pub(in crate::view) mod brand;
mod browser;
mod chat;
mod chat_agents_parts;
mod composer;
mod composer_chrome;
mod context_menu;
mod dashboard;
mod dialog_scroll;
mod editor_files_parts;
mod field;
mod fixup_parts;
mod floating_terminal;
mod forge_checks;
mod forge_pages;
mod forge_pr_edit;
mod forge_pr_files;
mod forge_projects;
mod git_parts;
mod glass;
mod history;
mod history_cli;
mod i18n;
mod image_lightbox;
mod inbox;
mod inspector;
mod mention_popup;
mod menu_icons;
mod mobile;
mod motion_parts;
mod onboarding;
mod orchestration;
mod overlay_dialogs;
mod overlays;
mod page;
mod pages;
mod pickers;
mod pixel_parts;
mod platform_cli_parts;
mod plugin_page;
mod prelude;
mod queue_panel;
mod settings;
mod settings_a_parts;
mod settings_b_parts;
mod shell;
mod sidebar_home_parts;
mod skills;
mod slash_popup;
mod stats;
mod tasks_page;
mod terminal;
mod terminal_browser_parts;
mod terminal_chips;
mod terminal_images;
mod text;
mod theme;
mod toasts;
mod todo_panel;
mod tour;
mod widgets;
mod worker;

pub(crate) fn view(state: &State, _cx: &mut Cx<State>) -> El {
    crate::theme_tokens::set_dark(state.theme_is_dark());
    crate::theme_tokens::set_high_contrast(state.system_high_contrast());
    crate::theme_tokens::motion::set_reduced(state.reduce_motion_effective());
    crate::theme_tokens::set_custom_theme(state.active_theme());
    crate::theme_tokens::set_density(state.settings_ui().prefs().is_compact());
    crate::theme_tokens::set_terminal_colors(state.terminal_colors());
    i18n::set_lang(state.lang());
    lumen_framework::render::set_ui_locale(state.lang().code());
    glass::set_active(state.window_glass_active() && !state.pane_prefs().appearance_reduce_effects);
    let width = state.panels().viewport.0.max(1.0);
    let height = state.panels().viewport.1.max(1.0);
    let widths = state.layout_widths();
    // The transcript re-reports its text lines below when a chat is on screen.
    state.report_selectable_lines(Vec::new());
    state.clear_field_boxes();
    state.begin_dialog_frame();
    // A terminal on screen reports its grid again below.
    state.report_terminal_grid(None);
    let menu_h = app_menu::menu_bar_height(state);
    let rtl = i18n::is_rtl();
    let mut root = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(glass::root(bg()));
    let settings_inset = state.settings_fullscreen() && width >= 816.0;
    if menu_h > 0.0 && !settings_inset {
        root = root.child(app_menu::menu_bar(state, width));
    }

    if settings_inset {
        // Settings fills the whole window as an inset modal over the app background: no menu
        // bar, rail, sidebar, tabs, inspector or status bar.
        root = root.child(settings::settings_page(
            state,
            width,
            height,
            "",
            (0.0, 0.0),
        ));
        if let Some(pill) = settings::status_pill::settings_status_pill(state, width, height, 0.0) {
            root = root.child(pill);
        }
    } else if state.settings_fullscreen() {
        // Narrow Settings keeps the top chrome so the traffic lights never sit on the header.
        let top = menu_h.max(32.0);
        let page_h = (height - top).max(200.0);
        root = root.child(settings::settings_page(
            state,
            width,
            page_h,
            "",
            (0.0, top),
        ));
        if let Some(pill) = settings::status_pill::settings_status_pill(state, width, page_h, top) {
            root = root.child(pill);
        }
    } else if state.page_fullscreen() {
        // Rail pages (Tasks, Stats, History, Artifacts, Skills): the rail stays and the page fills
        // the rest of the window between the menu bar and the status bar; no sidebar, inspector
        // or tab strip.
        let content_h = (height - state.status_bar_h() - menu_h).max(200.0);
        let mut top = row().size(Size::Fixed(width), Size::Fixed(content_h));
        let page = if state.page().is_none() {
            tasks_page(state, widths.main, content_h, "")
        } else {
            // The open page paints itself in `pages::page_overlay`.
            row().size(Size::Fixed(widths.main), Size::Fixed(content_h))
        };
        let centre = row()
            .size(Size::Fixed(widths.main), Size::Fixed(content_h))
            .fill(canvas())
            .child(page);
        if rtl {
            if widths.inspector > 0.0 {
                top = top.child(inspector(state, widths.inspector, content_h));
            }
            top = top
                .child(centre)
                .child(left_column(state, widths, content_h));
        } else {
            top = top
                .child(left_column(state, widths, content_h))
                .child(centre);
            if widths.inspector > 0.0 {
                top = top.child(inspector(state, widths.inspector, content_h));
            }
        }
        root = root.child(top);
        if state.pane_prefs().status_bar_visible {
            root = root.child(status_row(state, width));
        }
    } else {
        // Shell: rail/list and the pane card end above a full-width 24px status bar.
        let content_h = (height - state.status_bar_h() - menu_h).max(200.0);
        let mut top = row().size(Size::Fixed(width), Size::Fixed(content_h));
        // Right-to-left languages mirror the shell: inspector on the left, sidebar on the right.
        let main_x = if rtl {
            widths.inspector
        } else {
            (widths.rail + widths.sidebar).max(widths.rail)
        };
        let main = main_pane(
            state,
            widths.main,
            content_h,
            widths.inspector > 0.0,
            main_x,
        );
        if rtl {
            if widths.inspector > 0.0 {
                top = top.child(inspector(state, widths.inspector, content_h));
            }
            top = top.child(main).child(left_column(state, widths, content_h));
        } else {
            top = top.child(left_column(state, widths, content_h)).child(main);
            if widths.inspector > 0.0 {
                top = top.child(inspector(state, widths.inspector, content_h));
            }
        }
        root = root.child(top);
        if state.pane_prefs().status_bar_visible {
            root = root.child(status_row(state, width));
        }
    }

    if state.rail_hidden() && !state.settings_fullscreen() {
        let lip_y = menu_h + crate::theme_tokens::APP_HEADER_H;
        root = root.child(
            Pressable::new("rail.edge", tr("shell.rail.auto_hide"))
                .frame(row())
                .size(Size::Fixed(6.0), Size::Fixed((height - lip_y).max(0.0)))
                .fill(Color::TRANSPARENT)
                .absolute(0.0, lip_y),
        );
    }

    root = root.child(if cfg!(target_os = "macos") {
        traffic_lights(state)
    } else {
        window_controls(state, width)
    });

    // Resize seams sit above the panes so the pointer can grab them.
    if widths.sidebar > 0.0 {
        let left_width = (widths.rail + widths.sidebar).max(widths.rail);
        let seam_x = if rtl {
            width - left_width - 3.0
        } else {
            left_width - 3.0
        };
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
        let seam_x = if rtl {
            widths.inspector - 3.0
        } else {
            width - widths.inspector - 3.0
        };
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
    if let Some(overlay) = automations::automations_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = skills::skills_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = toasts::toast_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = floating_terminal::floating_terminal_overlay(state, width, height) {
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
    if let Some(overlay) = inspector::source_control_menus::confirm_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = bots_templates::bots_new_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = bots_templates::bots_import_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = bots_templates::bots_share_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = bots_templates::bots_templates_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = agents_catalog::agents_catalog_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = settings::select::settings_select_overlay(state) {
        root = root.child(overlay);
    }
    if let Some(overlay) = settings::mcp::mcp_catalog_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = settings::browser::browser_dialog_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = settings::remote::remote_dialog_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(ask) = state.browser_link_ask() {
        root = root.child(terminal_browser_parts::link_ask_dialog::overlay(
            state, ask, width, height,
        ));
    }
    if let Some(overlay) = context_menu_overlay(state) {
        root = root.child(overlay);
    }
    if let Some(overlay) = shell::tabs::tab_switcher_overlay(state, width, height) {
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
    if let Some(overlay) = overlay_dialogs::overlay_dialogs_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = image_lightbox::image_lightbox_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(overlay) = app_menu::app_menu_overlay(state, width, height) {
        root = root.child(overlay);
    }
    if let Some(tip) = tooltip_overlay(state, width, height) {
        root = root.child(tip);
    }
    if let Some((name, branch, (px, py), count)) = state.workspace_drag_preview() {
        let card_w = (widths.sidebar - 16.0).clamp(160.0, (width - 16.0).max(160.0));
        let card_h = if branch.is_empty() { 36.0 } else { 52.0 };
        let x = (px - 14.0).clamp(4.0, (width - card_w - 4.0).max(4.0));
        let y = (py - 12.0).clamp(4.0, (height - card_h - 4.0).max(4.0));
        let mut body = col()
            .size(Size::Fixed(card_w), Size::Fixed(card_h))
            .justify(Justify::Center)
            .gap(1.0)
            .padding(Edges::xy(11.0, 4.0))
            .child(fixed_label_medium(
                &fit_text(&name, FS_BODY, card_w - 48.0, true),
                FS_BODY,
                fg_text(),
                18.0,
            ));
        if !branch.is_empty() {
            body = body.child(fixed_label(
                &fit_text(&branch, FS_SMALL, card_w - 48.0, false),
                FS_SMALL,
                muted(),
                16.0,
            ));
        }
        let mut preview = row()
            .key("ws.drag.preview")
            .role("presentation")
            .size(Size::Fixed(card_w), Size::Fixed(card_h))
            .fill(t().card)
            .border(t().border, 1.0)
            .radius(RADIUS_MD)
            .shadow(lumen_framework::Shadow::sm())
            .align(Align::Center)
            .child(body)
            .absolute(x, y);
        if count > 1 {
            preview = preview.child(
                row()
                    .key("ws.drag.count")
                    .size(Size::Fixed(20.0), Size::Fixed(20.0))
                    .fill(t().primary)
                    .radius(RADIUS_LG)
                    .center()
                    .absolute(card_w - 28.0, 4.0)
                    .child(El::text(
                        count.to_string(),
                        FS_SMALL,
                        t().primary_foreground,
                    )),
            );
        }
        root = root.child(preview);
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
