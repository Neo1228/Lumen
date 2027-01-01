//! Lumen visual layer. Built entirely from Lumen retained elements.
//!
//! Layout: translucent left rail (agent/task status + sessions), center chat
//! column, translucent right inspector (workspace files or file viewer).

use crate::state::PageKind;
use crate::theme_tokens::SPACE_LG;
use crate::theme_tokens::SPACE_XS;
use crate::view::widgets::press::Pressable;
use lumen_framework::Cx;

use self::browser::browser_overlay;
use self::context_menu::context_menu_overlay;
use self::i18n::tr;
use self::inbox::inbox_page;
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
use self::widgets::{fixed_label, fixed_label_medium, is_hovered, lift};
use crate::view::theme::{CONTROL_INNER, LINE_H_BODY, LINE_H_SMALL};

pub(crate) mod about_dialog;
pub(crate) mod access;
mod agent_cards;
mod agents_catalog;
mod agents_registry;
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
mod brand_marks;
mod browser;
mod browser_design;
mod chat;
mod composer;
mod composer_chrome;
mod context_menu;
mod dashboard;
mod dialog_scroll;
mod evidence;
mod field;
mod floating_terminal;
mod forge_checks;
mod forge_pages;
mod forge_pr_edit;
mod forge_pr_files;
mod forge_projects;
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
mod mobile_screen;
mod onboarding;
mod orchestration;
mod overlay_dialogs;
mod overlays;
mod page;
mod pages;
mod panes;
mod pickers;
pub(crate) mod pinch;
mod plugin_page;
mod prelude;
mod queue_panel;
mod safe_mode;
mod settings;
mod shell;
mod skills;
mod slash_popup;
mod stats;
mod tasks_page;
mod terminal;
mod terminal_chips;
mod terminal_images;
mod text;
mod theme;
mod toasts;
mod todo_panel;
mod user_input_card;
mod widgets;
mod worker;

/// The process-wide settings of text: fallback locale, interface face, and the fonts documents
/// are drawn with.
fn apply_text_globals(state: &State) {
    lumen_framework::render::set_ui_locale(state.lang().code());
    lumen_framework::render::set_system_ui_font(state.pane_prefs().app_font_family == "system");
    crate::state::set_document_fonts(lumen_render::document_fonts);
}

/// The app's tick: the state's, and whether a worker's colours arrived, which the state does
/// not know of.
pub(crate) fn tick(state: &mut State) -> bool {
    let coloured = chat::code::arrived();
    state.tick() || coloured
}

pub(crate) fn view(state: &State, _cx: &mut Cx<State>) -> El {
    state.frame_begins();
    chat::code::begin_frame();
    inspector::viewer::forget_document_images();
    crate::theme_tokens::set_dark(state.theme_is_dark());
    crate::theme_tokens::set_high_contrast(state.system_high_contrast());
    crate::theme_tokens::motion::set_reduced(state.reduce_motion_effective());
    crate::theme_tokens::set_custom_theme(state.active_theme());
    crate::theme_tokens::set_terminal_colors(state.terminal_colors());
    i18n::set_lang(state.lang());
    apply_text_globals(state);
    glass::set_active(state.window_chrome_translucent());
    let width = state.panels().viewport.0.max(1.0);
    let height = state.panels().viewport.1.max(1.0);
    let widths = state.layout_widths();
    // The transcript re-reports its text lines below when a chat is on screen.
    state.report_selectable_lines(Vec::new());
    state.report_preview_lines("", Vec::new());
    state.clear_field_boxes();
    state.begin_dialog_frame();
    // A terminal on screen reports its grid again below.
    state.report_terminal_grid(None);
    let menu_h = app_menu::menu_bar_height(state);
    let rtl = i18n::is_rtl();
    let mut root = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(glass::root(bg()));
    if menu_h > 0.0 {
        root = root.child(app_menu::menu_bar(state, width));
    }

    if state.page_fullscreen() {
        // Every destination but the chat: the rail stays and the page fills the rest of the
        // window between the menu bar and the status bar; no sidebar, inspector or tab strip.
        let content_h = (height - state.status_bar_h() - menu_h).max(200.0);
        let mut top = row().size(Size::Fixed(width), Size::Fixed(content_h));
        let page = match state.page() {
            Some(PageKind::Settings) => {
                let x = if rtl { widths.inspector } else { widths.rail };
                settings::settings_page(state, widths.main, content_h, "", (x, menu_h))
            }
            Some(kind @ PageKind::Inbox) => {
                pages::routed_page(state, kind, widths.main, content_h, |body_h| {
                    inbox_page(state, widths.main, body_h, "")
                })
            }
            Some(kind @ PageKind::Tasks) => {
                pages::routed_page(state, kind, widths.main, content_h, |body_h| {
                    tasks_page(state, widths.main, body_h, "")
                })
            }
            // The other pages paint themselves in `pages::page_overlay`.
            _ => row().size(Size::Fixed(widths.main), Size::Fixed(content_h)),
        };
        let centre = row()
            .size(Size::Fixed(widths.main), Size::Fixed(content_h))
            .fill(canvas())
            .child(page);
        // Settings takes the rail's place, so its column would only leave an empty drag strip
        // in the tree.
        let left = (!state.settings_fullscreen()).then(|| left_column(state, widths, content_h));
        if rtl {
            if widths.inspector > 0.0 {
                top = top.child(inspector(state, widths.inspector, content_h));
            }
            top = top.child(centre).children(left);
        } else {
            top = top.children(left).child(centre);
            if widths.inspector > 0.0 {
                top = top.child(inspector(state, widths.inspector, content_h));
            }
        }
        root = root.child(top);
        if state.pane_prefs().status_bar_visible {
            root = root.child(status_row(state, width));
        }
        // Settings confirms a change where the eye is, above the status bar.
        if state.settings_fullscreen()
            && let Some(pill) =
                settings::status_pill::settings_status_pill(state, width, content_h, menu_h)
        {
            root = root.child(pill);
        }
    } else {
        // Shell: rail/list and the pane card end above a full-width 24px status bar.
        let content_h = (height - state.status_bar_h() - menu_h).max(200.0);
        let mut top = row().size(Size::Fixed(width), Size::Fixed(content_h));
        // Right-to-left languages mirror the shell: inspector on the left, sidebar on the right.
        let main_x = if rtl {
            if widths.inspector_overlay {
                0.0
            } else {
                widths.inspector
            }
        } else {
            (widths.rail + widths.sidebar).max(widths.rail)
        };
        // A drawer floats over the main pane, so only a column joins the row below.
        let column_w = if widths.inspector_overlay {
            0.0
        } else {
            widths.inspector
        };
        let main = main_pane(state, widths.main, content_h, column_w > 0.0, main_x);
        if rtl {
            if column_w > 0.0 {
                top = top.child(inspector(state, column_w, content_h));
            }
            top = top.child(main).child(left_column(state, widths, content_h));
        } else {
            top = top.child(left_column(state, widths, content_h)).child(main);
            if column_w > 0.0 {
                top = top.child(inspector(state, column_w, content_h));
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

    if widths.inspector_overlay && !state.page_fullscreen() {
        let area_h = (height - state.status_bar_h() - menu_h).max(200.0);
        root = root.child(shell::drawer::inspector_drawer(
            inspector(state, widths.inspector, area_h),
            width,
            widths.inspector,
            menu_h,
            area_h,
        ));
    }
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
    for (overlay, by) in window_overlays(state, width, height) {
        if let Some(overlay) = overlay {
            root = root.child(overlay.raise(by));
        }
    }
    if let Some((name, branch, (px, py), count)) = state.workspace_drag_preview() {
        let card_w = (widths.sidebar - 16.0).clamp(160.0, (width - 16.0).max(160.0));
        let card_h = if branch.is_empty() { 36.0 } else { 52.0 };
        let x = (px - 14.0).clamp(4.0, (width - card_w - 4.0).max(4.0));
        let y = (py - 12.0).clamp(4.0, (height - card_h - 4.0).max(4.0));
        let mut body = col()
            .size(Size::Fixed(card_w), Size::Fixed(card_h))
            .justify(Justify::Center)
            .gap(0.0)
            .padding(Edges::xy(SPACE_LG, SPACE_XS))
            .child(fixed_label_medium(
                &fit_text(&name, FS_BODY, card_w - 48.0, true),
                FS_BODY,
                fg_text(),
                LINE_H_BODY,
            ));
        if !branch.is_empty() {
            body = body.child(fixed_label(
                &fit_text(&branch, FS_SMALL, card_w - 48.0, false),
                FS_SMALL,
                muted(),
                LINE_H_SMALL,
            ));
        }
        let mut preview = row()
            .key("ws.drag.preview")
            .role("presentation")
            .size(Size::Fixed(card_w), Size::Fixed(card_h))
            .fill(t().surface_raised)
            .border(t().border, 1.0)
            .radius(RADIUS_MD)
            .shadow(theme::Elevation::Raised.shadow())
            .align(Align::Center)
            .child(body)
            .absolute(x, y)
            .raise(lift::DRAG);
        if count > 1 {
            preview = preview.child(
                row()
                    .key("ws.drag.count")
                    .size(Size::Fixed(CONTROL_INNER), Size::Fixed(CONTROL_INNER))
                    .fill(t().accent)
                    .radius(RADIUS_MD)
                    .center()
                    .absolute(card_w - 28.0, 4.0)
                    .child(El::text(count.to_string(), FS_SMALL, t().on_accent)),
            );
        }
        root = root.child(preview);
    }
    root
}

/// The window-level overlays in paint order, each with the band it is raised into.
fn window_overlays(state: &State, width: f32, height: f32) -> Vec<(Option<El>, u8)> {
    vec![
        (browser_overlay(state, width, height), lift::BROWSER),
        (pages::page_overlay(state, height), lift::PAGE),
        (
            automations::automations_overlay(state, width, height),
            lift::PANEL,
        ),
        (skills::skills_overlay(state, width, height), lift::PANEL),
        (
            safe_mode::safe_mode_overlay(state, width, height),
            lift::TOAST,
        ),
        (toasts::toast_overlay(state, width, height), lift::TOAST),
        (
            floating_terminal::floating_terminal_overlay(state, width, height),
            lift::FLOATING,
        ),
        (picker_dialog_overlay(state, width, height), lift::DIALOG),
        (
            shell::dialogs::nav_dialog_overlay(state, width, height)
                .or_else(|| shell::popovers::nav_popover_overlay(state, width, height)),
            lift::DIALOG,
        ),
        (
            inspector::source_control_menus::confirm_overlay(state, width, height),
            lift::DIALOG,
        ),
        (
            bots_templates::bots_new_overlay(state, width, height),
            lift::DIALOG,
        ),
        (
            bots_templates::bots_import_overlay(state, width, height),
            lift::DIALOG,
        ),
        (
            bots_templates::bots_share_overlay(state, width, height),
            lift::DIALOG,
        ),
        (
            bots_templates::bots_templates_overlay(state, width, height),
            lift::DIALOG,
        ),
        (
            agents_catalog::agents_catalog_overlay(state, width, height),
            lift::DIALOG,
        ),
        (
            settings::mcp::mcp_catalog_overlay(state, width, height),
            lift::DIALOG,
        ),
        (
            settings::browser::browser_dialog_overlay(state, width, height),
            lift::DIALOG,
        ),
        (
            settings::remote::remote_dialog_overlay(state, width, height),
            lift::DIALOG,
        ),
        (
            state
                .browser_link_ask()
                .map(|ask| shell::link_ask::overlay(state, ask, width, height)),
            lift::DIALOG,
        ),
        (
            onboarding::onboarding_overlay(state, width, height),
            lift::ONBOARDING,
        ),
        (onboarding::crash_overlay(state, width, height), lift::CRASH),
        (
            about_dialog::about_dialog_overlay(state, width, height),
            lift::ABOUT,
        ),
        (
            overlay_dialogs::overlay_dialogs_overlay(state, width, height),
            lift::PRODUCT_DIALOG,
        ),
        (
            image_lightbox::image_lightbox_overlay(state, width, height),
            lift::LIGHTBOX,
        ),
        (
            shell::tabs::tab_switcher_overlay(state, width, height),
            lift::SWITCHER,
        ),
        (settings::select::settings_select_overlay(state), lift::MENU),
        (context_menu_overlay(state), lift::MENU),
        (
            app_menu::app_menu_overlay(state, width, height),
            lift::APP_MENU,
        ),
        (tooltip_overlay(state, width, height), lift::TOOLTIP),
    ]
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
        seam = seam.child(row().size(Size::Fixed(1.0), Size::Fixed(h)).fill(t().ring));
    }
    seam
}

#[cfg(test)]
mod tests;
