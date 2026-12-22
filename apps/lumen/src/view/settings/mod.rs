//! The Settings page: a sidebar with search and one pane per topic, each pane a
//! stack of grouped cards. Panes live in their own files; this module lays the page out, builds
//! the active pane and scrolls to the row a search result or deep link names.

pub(super) mod about;
pub(super) mod accounts;
pub(super) mod agent;
mod agent_cli;
pub(super) mod artifacts;
mod bots;
mod bots_access;
mod bots_controls;
mod bots_home;
mod bots_items;
pub(super) mod browser;
pub(super) mod experimental;
pub(super) mod extensions;
pub(super) mod fields;
pub(super) mod general;
pub(super) mod general_sub;
pub(super) mod git_extra;
pub(super) mod glyphs;
pub(super) mod group_desc_ko;
pub(super) mod how_to;
pub(super) mod i18n;
pub(super) mod i18n_general;
pub(super) mod i18n_panes;
pub(super) mod i18n_workflow;
pub(super) mod integrations;
pub(super) mod ko_gaps;
pub(super) mod ko_integrations;
pub(super) mod ko_set_a;
pub(super) mod ko_shortcuts;
pub(super) mod link_row;
pub(super) mod mcp;
pub(super) mod metrics;
pub(super) mod mobile;
pub(super) mod nav;
pub(super) mod orchestration;
pub(super) mod panes_b_ko;
mod platform_rows;
mod plugin_detail;
pub(super) mod qr;
pub(super) mod quick;
pub(super) mod remote;
pub(super) mod repo;
pub(super) mod rows;
pub(super) mod select;
pub(super) mod sharing;
pub(super) mod shortcuts;
pub(super) mod shortcuts_pane;
pub(super) mod skills;
pub(super) mod status_pill;
pub(super) mod system;
pub(super) mod tasks;
mod terminal_themes;
pub(super) mod usage;

use crate::state::{FieldBox, ScrollRegion, SettingsField, SettingsPane};
use crate::view::field::{key_rect, key_rects};
use crate::view::page::{page_column, scrollable_page_thumb};
use crate::view::prelude::*;
use crate::view::settings::metrics::PAGE_TITLE_H_PX;
use crate::view::settings::nav::{
    HEADER_H, NARROW_W, SHEET_W, SIDEBAR_W, settings_header, settings_sidebar,
};
use crate::view::settings::rows::{SettingsCols, settings_group_cards};
use crate::view::theme::{divider, edges, fg_text, muted};
use crate::view::widgets::{blank, fixed_label, fixed_label_semibold, spacer};

pub(super) fn settings_page(
    state: &State,
    main_w: f32,
    height: f32,
    key_prefix: &str,
    origin: (f32, f32),
) -> El {
    i18n::set_lang(state.lang());
    select::reset();
    rows::set_compact_density(
        state.settings_ui().prefs().density == crate::state::Density::Compact,
    );
    let narrow = main_w < NARROW_W;
    if narrow {
        // Below 816px the sidebar is a left sheet (`w-72`) opened from the header button; typing
        // into the search field also shows it, since the field lives in the sheet.
        let sheet_open = state.settings_ui().nav_open()
            || state.settings_ui().focus() == Some(SettingsField::Search);
        let page = pane_view(state, main_w, height, key_prefix, true, origin);
        if !sheet_open {
            return row()
                .size(Size::Fixed(main_w), Size::Fixed(height))
                .align(Align::Start)
                .enter(crate::view::widgets::enter::settings_shell(&format!(
                    "{key_prefix}settings.shell"
                )))
                .child(page);
        }
        let sheet_w = SHEET_W.min(main_w);
        let sidebar = settings_sidebar(state, key_prefix, sheet_w - 1.0, height);
        report_sidebar_search(state, key_prefix, &sidebar, origin);
        let panel = row()
            .key(format!("{key_prefix}settings.sheet"))
            .size(Size::Fixed(sheet_w), Size::Fixed(height))
            .absolute(0.0, 0.0)
            .fill(t().worktree_sidebar)
            .child(sidebar)
            .child(
                row()
                    .size(Size::Fixed(1.0), Size::Fixed(height))
                    .fill(t().worktree_sidebar_border),
            );
        let scrim = crate::view::widgets::scrim(
            &format!("{key_prefix}settings.sheet.scrim"),
            &i18n::tr("settings.show_settings_navigation"),
            main_w,
            height,
            crate::view::theme::SHEET_SCRIM_ALPHA,
            |s: &mut State| {
                if s.settings_ui().nav_open() {
                    s.settings_toggle_nav();
                }
                s.settings_blur();
            },
        );
        return row()
            .size(Size::Fixed(main_w), Size::Fixed(height))
            .align(Align::Start)
            .enter(crate::view::widgets::enter::settings_shell(&format!(
                "{key_prefix}settings.shell"
            )))
            .child(page)
            .child(crate::view::widgets::modal_overlay(
                main_w, height, scrim, panel,
            ));
    }
    // Reference `SettingsFull`: a 16px-inset rounded modal over a dimmed scrim. The sidebar
    // keeps its full height inside the modal; the pane scrolls within the remaining width.
    const INSET: f32 = 16.0;
    // Reference SettingsFull insets the modal from the top and left only; the panel runs to
    // the right and bottom edges of the window (top corners rounded, bottom square). Off
    // macOS the app draws minimize/maximize/close in the top-right 36px strip, so the panel
    // starts below it and the pane header never collides with the controls.
    let top_inset = if cfg!(target_os = "macos") {
        INSET
    } else {
        crate::theme_tokens::APP_HEADER_H + 8.0
    };
    let panel_w = (main_w - INSET).max(320.0);
    let panel_h = (height - top_inset).max(240.0);
    let content_w = panel_w - SIDEBAR_W - 1.0;
    let sidebar = settings_sidebar(state, key_prefix, SIDEBAR_W, panel_h);
    report_sidebar_search(
        state,
        key_prefix,
        &sidebar,
        (origin.0 + INSET, origin.1 + top_inset),
    );
    let panel = row()
        .key(format!("{key_prefix}settings.dialog"))
        .role("dialog")
        .label(i18n::tr("agents.settings"))
        .size(Size::Fixed(panel_w), Size::Fixed(panel_h))
        .absolute(INSET, top_inset)
        .fill(t().background)
        .border(divider(), 1.0)
        .radius_top(12.0)
        .clip()
        .child(sidebar)
        .child(
            row()
                .size(Size::Fixed(1.0), Size::Fixed(panel_h))
                .fill(t().worktree_sidebar_border),
        )
        .child(pane_view(
            state,
            content_w,
            panel_h,
            key_prefix,
            false,
            (origin.0 + INSET + SIDEBAR_W + 1.0, origin.1 + top_inset),
        ));
    // Fullscreen settings sit inset on the app background (dark #0a0a0a / light #fff), not a
    // dimmed scrim; clicking the outer ring still closes Settings.
    let scrim_el = row()
        .key(format!("{key_prefix}settings.scrim"))
        .role("button")
        .label(i18n::tr("settings.close_settings"))
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .fill(t().background)
        .enter(crate::view::widgets::enter::scrim(&format!(
            "{key_prefix}settings.scrim"
        )))
        .on_press(|s: &mut State| s.settings_back());
    col()
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .align(Align::Start)
        .enter(crate::view::widgets::enter::settings_shell(&format!(
            "{key_prefix}settings.shell"
        )))
        .child(scrim_el)
        .child(panel)
}

fn report_sidebar_search(state: &State, key_prefix: &str, sidebar: &El, origin: (f32, f32)) {
    let key = format!("{key_prefix}settings.field.search");
    let Some((x, y, w, h)) = key_rect(sidebar, &key) else {
        return;
    };
    let has_text = !state.settings_ui().query().is_empty();
    let inner = w - 2.0 - 22.0 - 16.0 - 8.0 - if has_text { 28.0 } else { 0.0 };
    state.report_field_box(
        &key,
        FieldBox {
            x: origin.0 + x + 1.0 + 11.0 + 16.0 + 8.0,
            y: origin.1 + y + (h - 18.0) / 2.0,
            w: inner.max(24.0),
            h: 18.0,
            font: crate::view::theme::FS_BODY,
        },
    );
}

/// Header plus the scrolled pane.
fn pane_view(
    state: &State,
    width: f32,
    height: f32,
    key_prefix: &str,
    narrow: bool,
    origin: (f32, f32),
) -> El {
    let scrolled = state.scroll().settings_scroll > 0.0;
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(t().background)
        .child(settings_header(state, key_prefix, width, narrow, scrolled))
        .child(pane_page(
            state,
            width,
            height - HEADER_H,
            key_prefix,
            (origin.0, origin.1 + HEADER_H),
        ))
}

/// The rows of `pane`, group markers included.
fn pane_rows(state: &State, pane: SettingsPane, cols: SettingsCols, kp: &str) -> Vec<El> {
    let content_w = cols.content_w;
    match pane {
        SettingsPane::General => match state.settings_ui().sub() {
            Some(sub) => general_sub::sub_rows(state, sub, cols, kp),
            None => general::general_rows(state, cols, kp),
        },
        SettingsPane::Appearance => general::appearance_rows(state, cols, kp),
        SettingsPane::Agent => {
            let mut rows = agent_cli::agent_cli_rows(state, cols, kp);
            rows.extend(agent::agent_rows(state, cols, kp));
            rows
        }
        SettingsPane::Accounts => accounts::accounts_rows(state, cols, kp),
        SettingsPane::Mcp => mcp::mcp_rows(state, cols, kp),
        SettingsPane::Plugins => extensions::plugins_rows(state, content_w, kp),
        SettingsPane::Automations => extensions::automations_rows(state, cols, kp),
        SettingsPane::Editor => agent::editor_rows(state, cols, kp),
        SettingsPane::Terminal => agent::terminal_rows(state, cols, kp),
        SettingsPane::Git => repo::git_rows(state, cols, kp),
        SettingsPane::Projects => extensions::projects_rows(state, content_w, kp),
        SettingsPane::Repository => repo::repository_rows(state, cols, kp),
        SettingsPane::Notifications => general::notifications_rows(state, cols, kp),
        SettingsPane::Shortcuts => rows::anchor_first_row(
            state,
            kp,
            "shortcuts",
            shortcuts::shortcuts_rows(state, content_w, kp),
        ),
        SettingsPane::Mobile => mobile::mobile_rows(state, cols, kp),
        SettingsPane::Privacy => system::privacy_rows(state, cols, kp),
        SettingsPane::Advanced => system::advanced_rows(state, cols, kp),
        SettingsPane::About => about::about_rows(state, cols, kp),
        SettingsPane::Skills => skills::skills_rows(state, cols, kp),
        SettingsPane::Artifacts => artifacts::artifacts_rows(state, cols, kp),
        SettingsPane::Usage => usage::usage_rows(state, cols, kp),
        SettingsPane::Bots => bots::bots_rows(state, cols, kp),
        SettingsPane::QuickCommands => quick::quick_rows(state, cols, kp),
        SettingsPane::Orchestration => orchestration::orchestration_rows(state, cols, kp),
        SettingsPane::Tasks => tasks::tasks_rows(state, cols, kp),
        SettingsPane::Integrations => integrations::integrations_rows(state, cols, kp),
        SettingsPane::Browser => browser::browser_rows(state, cols, kp),
        SettingsPane::ComputerUse => browser::computer_use_rows(state, cols, kp),
        SettingsPane::Voice => agent::dictation_rows(state, cols, kp),
        SettingsPane::Remote => remote::remote_rows(state, cols, kp),
        SettingsPane::Sharing => sharing::sharing_rows(state, cols, kp),
        SettingsPane::Experimental => experimental::experimental_rows(state, cols, kp),
    }
}

/// Vertical position of the element keyed `key` in a column of fixed-height children.
fn anchor_y(children: &[El], mut y: f32, key: &str) -> Option<f32> {
    use lumen_framework::Position;
    for child in children {
        if child.key.as_deref() == Some(key) {
            return Some(y);
        }
        match child.style.position {
            Position::Flow => {
                // A card's rows start inside its 1px border.
                if let Some(found) = anchor_y(&child.children, y + 1.0, key) {
                    return Some(found);
                }
                if let Size::Fixed(h) = child.style.height {
                    y += h;
                }
            }
            Position::Absolute { y: ay, .. } => {
                // An absolutely placed child (such as a shadowed group card) does not advance
                // the flow, but its descendants still have a page position.
                if let Some(found) = anchor_y(&child.children, y + ay, key) {
                    return Some(found);
                }
            }
            Position::Backdrop { .. } | Position::Anchored(_) => {}
        }
    }
    None
}

fn pane_page(state: &State, main_w: f32, height: f32, key_prefix: &str, origin: (f32, f32)) -> El {
    let pane = state.settings_ui().pane();
    let (mut page, outer_w) = page_column(state, main_w, height);
    // settings-page-renderer.tsx:309 `mx-auto max-w-[784px] px-8`: border-box, so 720px of content;
    // `pt-6`. A group card adds its 1px border and `px-5` (SettingsGroup.tsx:11,84) on each side.
    let wide_plugins = pane == SettingsPane::Plugins;
    let outer_w = if wide_plugins {
        // `max-w-6xl` (1152px) with `px-8` on both sides: `outer_w` is the content box inside
        // that padding, matching the card width the group wrapper lays out.
        let w = (main_w.clamp(0.0, 1152.0) - 64.0)
            .max(0.0)
            .min((main_w - 16.0).max(0.0));
        page = col()
            .size(Size::Fixed(w), Size::Fixed(height))
            .padding(edges(0.0, 24.0, 0.0, 16.0))
            .gap(0.0)
            .clip();
        w
    } else {
        outer_w.min(720.0)
    };
    page = page
        .size(Size::Fixed(outer_w), Size::Fixed(height))
        .padding(if wide_plugins {
            edges(0.0, 24.0, 0.0, 16.0)
        } else {
            // A sub-page's back-arrow title row keeps the 24px; a pane title sits 2px higher.
            let top = if state.settings_ui().sub().is_some() {
                24.0
            } else {
                22.0
            };
            edges(0.0, top, 0.0, 16.0)
        });
    // Both layouts pass the page content width above; the card's `px-5` and 1px border take 42px.
    let content_w = outer_w - 42.0;
    let control_w = 214.0_f32;
    let stacked = content_w < control_w + 12.0 + 8.0 + 180.0;
    let label_w = if stacked {
        (content_w - 8.0).max(80.0)
    } else {
        (content_w - control_w - 12.0 - 8.0).max(120.0)
    };
    let cols = SettingsCols {
        small: false,
        stacked,
        content_w,
        label_w,
    };
    rows::set_content_width(content_w);
    let title = i18n::tr(pane.nav_title()).to_string();
    let title_row = match (pane, state.settings_ui().sub()) {
        (SettingsPane::General, Some(sub)) => general_sub::sub_title(state, key_prefix, sub),
        _ => row()
            .key(format!("{key_prefix}settings.title"))
            .heading(1)
            .label(title.clone())
            .size(Size::Grow(1.0), Size::Fixed(PAGE_TITLE_H_PX))
            .align(Align::Center)
            // 24px semibold on a 30px line, then 24px to the first group.
            .child(fixed_label_semibold(
                &title,
                24.0,
                fg_text(),
                PAGE_TITLE_H_PX,
            )),
    };
    // Under the title: a 14px muted line (`mt-1`), then 24px to the first group. A sub-page has none.
    let description = match state.settings_ui().sub() {
        Some(_) if pane == SettingsPane::General => None,
        _ => pane.description().map(|text| i18n::tr(text).to_string()),
    };
    let title_row = if pane == SettingsPane::Plugins {
        // The reference puts Add plugin and the overflow button at the right of the title.
        row()
            .size(Size::Grow(1.0), Size::Fixed(PAGE_TITLE_H_PX))
            .align(Align::Center)
            .child(title_row)
            .child(extensions::plugins_header_actions(state, key_prefix))
    } else {
        title_row
    };
    page = page.child(title_row);
    page = match description {
        Some(text) => {
            let lines = crate::view::text::wrap_to_width(&text, 14.0, outer_w, false);
            let mut block = col().size(Size::Grow(1.0), Size::Fixed(lines.len() as f32 * 20.0));
            for line in &lines {
                block = block.child(fixed_label(line, 14.0, muted(), 20.0));
            }
            page.child(blank(4.0)).child(block).child(blank(24.0))
        }
        None => page.child(blank(24.0)),
    };
    page = page
        .children(pane_rows(state, pane, cols, key_prefix))
        .child(spacer());
    let page = settings_group_cards(page, outer_w, key_prefix);
    // A pending search result or deep link: find its row and scroll there this frame.
    let mut scroll = state.scroll().settings_scroll;
    if let Some(anchor) = state.settings_ui().pending_anchor() {
        let key = format!("{key_prefix}settings.row.{anchor}");
        if let Some(y) = anchor_y(&page.children, page.style.padding.top, &key) {
            state.settings_ui().anchor_at(y);
            scroll = (y - 16.0).max(0.0);
        }
    }
    let page_x = origin.0 + ((main_w - outer_w) * 0.5).floor();
    let page_y = origin.1 - scroll;
    // An open select hangs under its trigger: find the trigger on the page and place the list.
    if let Some(trigger) = select::pending_trigger_key()
        && let Some(Some((x, y, w, h))) = key_rects(&page, &[trigger.as_str()]).first().copied()
    {
        select::place((page_x + x, page_y + y, w, h), state.panels().viewport);
    }
    let keys: Vec<String> = SettingsField::ALL
        .iter()
        .map(|field| format!("{key_prefix}settings.field.{}", field.slug()))
        .collect();
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    for (key, rect) in keys.iter().zip(key_rects(&page, &refs)) {
        let Some((x, y, w, h)) = rect else {
            continue;
        };
        state.report_field_box(
            key,
            FieldBox {
                x: page_x + x + 1.0 + fields::FIELD_PAD_X,
                y: page_y + y + (h - 18.0) / 2.0,
                w: (w - 2.0 - 2.0 * fields::FIELD_PAD_X).max(24.0),
                h: 18.0,
                font: fields::FIELD_FS,
            },
        );
    }
    // The page scrollbar stays hidden at rest and shows while the pointer is over the page.
    let (px, py) = state.input().pointer;
    let over_page =
        px >= origin.0 && px < origin.0 + main_w && py >= origin.1 && py < origin.1 + height;
    scrollable_page_thumb(
        state,
        Some(ScrollRegion::Settings),
        page,
        scroll,
        outer_w,
        height,
        main_w,
        over_page,
    )
}
