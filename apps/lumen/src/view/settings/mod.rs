//! The Settings page: a sidebar with search and one pane per topic, each pane a
//! stack of grouped cards. Panes live in their own files; this module lays the page out, builds
//! the active pane and scrolls to the row a search result or deep link names.

pub(super) mod about;
pub(super) mod accounts;
pub(super) mod agent;
pub(super) mod artifacts;
pub(super) mod browser;
pub(super) mod experimental;
pub(super) mod extensions;
pub(super) mod fields;
pub(super) mod general;
pub(super) mod git_extra;
pub(super) mod i18n;
pub(super) mod i18n_panes;
pub(super) mod i18n_workflow;
pub(super) mod mcp;
pub(super) mod metrics;
pub(super) mod mobile;
pub(super) mod nav;
pub(super) mod qr;
pub(super) mod quick;
pub(super) mod remote;
pub(super) mod repo;
pub(super) mod rows;
pub(super) mod select;
pub(super) mod shortcuts;
pub(super) mod skills;
pub(super) mod system;
pub(super) mod tasks;

use crate::state::{FieldBox, ScrollRegion, SettingsField, SettingsPane};
use crate::view::field::{key_rect, key_rects};
use crate::view::page::{page_column, scrollable_page};
use crate::view::prelude::*;
use crate::view::settings::nav::{
    HEADER_H, NARROW_W, SIDEBAR_W, settings_header, settings_sidebar,
};
use crate::view::settings::rows::{SettingsCols, settings_group_cards};
use crate::view::theme::{edges, fg_text};
use crate::view::widgets::{blank, fixed_label_semibold, spacer};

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
        let body = if state.settings_ui().nav_open() {
            let sidebar = settings_sidebar(state, key_prefix, main_w, height);
            report_sidebar_search(state, key_prefix, &sidebar, origin);
            sidebar
        } else {
            pane_view(state, main_w, height, key_prefix, true, origin)
        };
        return row()
            .size(Size::Fixed(main_w), Size::Fixed(height))
            .align(Align::Start)
            .child(body);
    }
    let content_w = main_w - SIDEBAR_W - 1.0;
    let sidebar = settings_sidebar(state, key_prefix, SIDEBAR_W, height);
    report_sidebar_search(state, key_prefix, &sidebar, origin);
    row()
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .align(Align::Start)
        .child(sidebar)
        .child(
            row()
                .size(Size::Fixed(1.0), Size::Fixed(height))
                .fill(t().worktree_sidebar_border),
        )
        .child(pane_view(
            state,
            content_w,
            height,
            key_prefix,
            false,
            (origin.0 + SIDEBAR_W + 1.0, origin.1),
        ))
}

fn report_sidebar_search(state: &State, key_prefix: &str, sidebar: &El, origin: (f32, f32)) {
    let key = format!("{key_prefix}settings.field.search");
    let Some((x, y, w, h)) = key_rect(sidebar, &key) else {
        return;
    };
    let has_text = !state.settings_ui().query().is_empty();
    let inner = w - 2.0 - 16.0 - 16.0 - 8.0 - 8.0 - if has_text { 28.0 } else { 0.0 };
    state.report_field_box(
        &key,
        FieldBox {
            x: origin.0 + x + 1.0 + 8.0 + 16.0 + 8.0,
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
        SettingsPane::General => general::general_rows(state, cols, kp),
        SettingsPane::Appearance => general::appearance_rows(state, cols, kp),
        SettingsPane::Agent => {
            let mut rows = agent::agent_rows(state, cols, kp);
            rows.extend(accounts::accounts_rows(state, cols, kp));
            rows
        }
        SettingsPane::Mcp => mcp::mcp_rows(state, cols, kp),
        SettingsPane::Plugins => extensions::plugins_rows(state, content_w, kp),
        SettingsPane::Automations => extensions::automations_rows(state, content_w, kp),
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
        SettingsPane::QuickCommands => quick::quick_rows(state, cols, kp),
        SettingsPane::Tasks => tasks::tasks_rows(state, cols, kp),
        SettingsPane::Browser => browser::browser_rows(state, cols, kp),
        SettingsPane::Voice => agent::dictation_rows(state, cols, kp),
        SettingsPane::Remote => remote::remote_rows(state, cols, kp),
        SettingsPane::Experimental => experimental::experimental_rows(state, cols, kp),
    }
}

/// Vertical position of the element keyed `key` in a column of fixed-height children.
fn anchor_y(children: &[El], mut y: f32, key: &str) -> Option<f32> {
    for child in children {
        if child.key.as_deref() == Some(key) {
            return Some(y);
        }
        // A card's rows start inside its 1px border.
        if let Some(found) = anchor_y(&child.children, y + 1.0, key) {
            return Some(found);
        }
        if let Size::Fixed(h) = child.style.height {
            y += h;
        }
    }
    None
}

fn pane_page(state: &State, main_w: f32, height: f32, key_prefix: &str, origin: (f32, f32)) -> El {
    let pane = state.settings_ui().pane();
    let (mut page, outer_w) = page_column(state, main_w, height);
    // settings-page-renderer.tsx:309 `mx-auto max-w-[784px] px-8`: border-box, so 720px of content;
    // `pt-6`. A group card adds its 1px border and `px-5` (SettingsGroup.tsx:11,84) on each side.
    let outer_w = outer_w.min(720.0);
    page = page
        .size(Size::Fixed(outer_w), Size::Fixed(height))
        .padding(edges(0.0, 24.0, 0.0, 16.0));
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
    let title = i18n::tr(pane.title()).to_string();
    page = page
        .child(
            // 24px semibold on a 32px line, then 24px to the first group.
            row()
                .key(format!("{key_prefix}settings.title"))
                .heading(1)
                .label(title.clone())
                .size(Size::Grow(1.0), Size::Fixed(32.0))
                .align(Align::Center)
                .child(fixed_label_semibold(&title, 24.0, fg_text(), 32.0)),
        )
        .child(blank(24.0))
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
                x: page_x + x + 1.0 + 10.0,
                y: page_y + y + (h - 18.0) / 2.0,
                w: (w - 22.0).max(24.0),
                h: 18.0,
                font: crate::view::theme::FS_BODY,
            },
        );
    }
    scrollable_page(
        state,
        Some(ScrollRegion::Settings),
        page,
        scroll,
        outer_w,
        height,
        main_w,
    )
}
