//! Shortcuts pane of the Settings page: a heading with file actions, a filter panel (search,
//! status, category and scope with counts) beside tall action rows. A row shows the title, a
//! scope chip with its description and the chord chips with a per-row menu; clicking a chord
//! records a new one. Below 700px the filter panel collapses into selects above the list.

use crate::view::theme::{FS_TINY, ICON_MD, ICON_SM, RADIUS_SM};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::keys::{KeyStyle, key_cap};
use std::sync::Arc;

use crate::state::{
    SettingsField, ShortcutCategory, ShortcutConflict, ShortcutGroup, ShortcutRow, ShortcutScope,
};
use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::settings::fields::{BUTTON_H, outline_button, text_field_sized};
use crate::view::settings::i18n::{lang, tr as tr_uncached};
use crate::view::settings::metrics::{
    CARD_PAD_X_PX, CARD_RADIUS_PX, DESC_FS_PX, DESC_LINE_H_PX, GROUP_GAP_PX, GROUP_HEADING_FS_PX,
    GROUP_HEADING_H_PX, GROUP_SPACING_PX, TITLE_FS_PX, TITLE_LINE_H_PX,
};
use crate::view::settings::rows::{SettingsCols, settings_select_row};
use crate::view::settings::select::{self, Entry};
use crate::view::text::{fit_text, text_width_px, wrap_to_width};
use crate::view::theme::{
    ALPHA_HOVER, FS_SMALL, RADIUS_MD, control_border, dim, fg_body, fg_text, muted, over, red, wash,
};
use crate::view::widgets::{blank, fixed_label, fixed_label_semibold, is_hovered, small_button};

const ELLIPSIS: &str = include_str!("../../../../../assets/icons/ellipsis.svg");

/// Page width from which the filter panel sits beside the list (`@min-[720px]` less the card
/// border the reference measures from).
const WIDE_MIN_W: f32 = 700.0;
/// Width of the filter panel (`16rem`) and the gap to the list (`gap-6`).
const RAIL_W: f32 = 256.0;
const COL_GAP: f32 = 24.0;
/// Height of a status item (`py-1.5 text-xs`) and its gap; category and scope items are denser.
const STATUS_ITEM_H: f32 = 28.0;
const FACET_ITEM_H: f32 = 24.0;
/// Row geometry, measured on the reference's narrow row (title, chip line, chords).
const ROW_PAD_TOP: f32 = 14.0;
const ROW_PAD_BOTTOM: f32 = 17.0;
const TITLE_CHIP_GAP: f32 = 5.0;
const CHIP_H: f32 = 21.0;
const CHIP_KEYS_GAP: f32 = 8.0;
const CAP_H: f32 = 20.0;
const RECORDER_H: f32 = 28.0;
const CONTROL_GAP: f32 = 6.0;
const HINT_LINE_H: f32 = 16.0;

thread_local! {
    /// Translations already looked up: the catalog scan is linear, the pane asks hundreds of times a frame.
    static TR_CACHE: std::cell::RefCell<
        std::collections::HashMap<(crate::state::Language, String), String>,
    > = std::cell::RefCell::new(std::collections::HashMap::new());
}

fn tr(text: &str) -> String {
    let language = lang();
    TR_CACHE.with(|cache| {
        if let Some(found) = cache.borrow().get(&(language, text.to_owned())) {
            return found.clone();
        }
        let value = tr_uncached(text);
        cache
            .borrow_mut()
            .insert((language, text.to_owned()), value.clone());
        value
    })
}

/// The catalog template `id` in the page language with `pairs` filled in.
fn fmt(id: &str, pairs: &[(&str, &str)]) -> String {
    let args: Vec<(&str, crate::state::i18n::Arg<'_>)> = pairs
        .iter()
        .map(|(name, value)| (*name, crate::state::i18n::Arg::Str(value)))
        .collect();
    crate::view::i18n::tr_args(id, &args)
}

// ---- filters ---------------------------------------------------------------------------

/// What the pane filters by: the three facets and the typed query.
#[derive(Clone, Copy)]
struct Filters<'a> {
    status: usize,
    category: usize,
    scope: usize,
    query: &'a str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Facet {
    None,
    Status,
    Category,
    Scope,
}

fn category_index(category: ShortcutCategory) -> usize {
    ShortcutCategory::ALL
        .iter()
        .position(|c| *c == category)
        .map_or(0, |index| index + 1)
}

fn scope_index(scope: ShortcutScope) -> usize {
    ShortcutScope::ALL
        .iter()
        .position(|s| *s == scope)
        .map_or(0, |index| index + 1)
}

fn status_matches(row: &ShortcutRow, status: usize) -> bool {
    match status {
        1 => row.modified,
        2 => row.chords.is_empty(),
        3 => row.conflict,
        _ => true,
    }
}

/// The description line under a row title.
fn description(row: &ShortcutRow) -> String {
    fmt(
        "settings.shortcuts_category_shortcut",
        &[("category", &tr(row.category.title()))],
    )
}

fn query_matches(row: &ShortcutRow, query: &str) -> bool {
    if query.trim().is_empty() {
        return true;
    }
    let haystack = format!(
        "{} {} {} {} {}",
        tr(row.title),
        row.title,
        row.id,
        tr(row.category.title()),
        row.chords.join(" ")
    )
    .to_lowercase();
    query
        .split_whitespace()
        .all(|term| haystack.contains(&term.to_lowercase()))
}

/// Whether `row` passes every facet except `skip` (so a facet's counts ignore its own choice).
fn passes(row: &ShortcutRow, filters: Filters<'_>, skip: Facet) -> bool {
    (skip == Facet::Status || status_matches(row, filters.status))
        && (skip == Facet::Category
            || filters.category == 0
            || category_index(row.category) == filters.category)
        && (skip == Facet::Scope || filters.scope == 0 || scope_index(row.scope) == filters.scope)
        && query_matches(row, filters.query)
}

fn count(
    rows: &[&ShortcutRow],
    filters: Filters<'_>,
    skip: Facet,
    extra: impl Fn(&ShortcutRow) -> bool,
) -> usize {
    rows.iter()
        .filter(|row| passes(row, filters, skip) && extra(row))
        .count()
}

/// Every facet option with its label and count: status, category, scope.
struct Facets {
    status: Vec<(String, usize)>,
    category: Vec<(String, usize)>,
    scope: Vec<(String, usize)>,
}

fn facets(rows: &[&ShortcutRow], filters: Filters<'_>) -> Facets {
    let status_names = [
        "settings.shortcuts_filter_all",
        "settings.shortcuts_filter_modified",
        "settings.unassigned",
        "settings.shortcuts_filter_conflicts",
    ];
    let status = status_names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            (
                tr(name),
                count(rows, filters, Facet::Status, |row| {
                    status_matches(row, index)
                }),
            )
        })
        .collect();
    let mut category = vec![(
        tr("settings.shortcuts_filter_all"),
        count(rows, filters, Facet::Category, |_| true),
    )];
    for item in ShortcutCategory::ALL {
        category.push((
            tr(item.title()),
            count(rows, filters, Facet::Category, |row| row.category == item),
        ));
    }
    let mut scope = vec![(
        tr("settings.shortcuts_filter_all"),
        count(rows, filters, Facet::Scope, |_| true),
    )];
    for item in ShortcutScope::ALL {
        scope.push((
            tr(item.title()),
            count(rows, filters, Facet::Scope, |row| row.scope == item),
        ));
    }
    Facets {
        status,
        category,
        scope,
    }
}

// ---- entry point -----------------------------------------------------------------------

pub(in crate::view) fn shortcuts_rows(state: &State, content_w: f32, key_prefix: &str) -> Vec<El> {
    let outer_w = content_w + 42.0;
    let groups = state.shortcut_groups();
    let ui = state.settings_ui();
    let all: Vec<&ShortcutRow> = groups.iter().flat_map(|group| group.rows.iter()).collect();
    let filters = Filters {
        status: ui.shortcut_filter(),
        category: ui.shortcut_category(),
        scope: ui.shortcut_scope(),
        query: ui.text(SettingsField::ShortcutSearch),
    };
    let facets = facets(&all, filters);
    let visible: Vec<&ShortcutGroup> = groups.iter().collect();
    let shown: usize = all
        .iter()
        .filter(|row| passes(row, filters, Facet::None))
        .count();

    let mut out: Vec<El> = Vec::new();
    let mut above = 0.0_f32;
    let push = |out: &mut Vec<El>, above: &mut f32, el: El| {
        if let Size::Fixed(h) = el.style.height {
            *above += h;
        }
        out.push(el);
    };
    push(
        &mut out,
        &mut above,
        policy_card(state, outer_w, key_prefix),
    );
    push(&mut out, &mut above, blank(GROUP_SPACING_PX));
    push(
        &mut out,
        &mut above,
        heading_row(state, outer_w, key_prefix),
    );
    for problem in state.shortcut_diagnostics() {
        push(&mut out, &mut above, problem_row(problem, outer_w));
    }
    if state.shortcuts_reset_pending() {
        push(&mut out, &mut above, reset_bar(state, outer_w, key_prefix));
    }
    push(&mut out, &mut above, blank(14.0));

    let wide = outer_w >= WIDE_MIN_W;
    let list_w = if wide {
        outer_w - RAIL_W - COL_GAP
    } else {
        outer_w
    };
    let (list, list_h) = list_column(state, key_prefix, &visible, filters, list_w);
    if wide {
        let rail_el = rail(state, key_prefix, &facets, filters, shown, all.len());
        let rail_h = fixed_h(&rail_el);
        // Keep the panel in view while the long list scrolls, when it fits the window.
        let viewport_h = state.panels().viewport.1;
        let scroll = state.scroll().settings_scroll;
        let body_top = above + 22.0 + 32.0 + 4.0 + 20.0 + 24.0;
        let room = (list_h - rail_h).max(0.0);
        let sticky = if rail_h + 80.0 <= viewport_h {
            (scroll + 16.0 - body_top).clamp(0.0, room)
        } else {
            0.0
        };
        let body_h = list_h.max(rail_h + sticky);
        out.push(
            row()
                .size(Size::Fixed(outer_w), Size::Fixed(body_h))
                .align(Align::Start)
                .child(
                    col()
                        .size(Size::Fixed(RAIL_W), Size::Fixed(body_h))
                        .child(blank(sticky))
                        .child(rail_el),
                )
                .child(row().size(Size::Fixed(COL_GAP), Size::Fixed(1.0)))
                .child(list),
        );
    } else {
        let bar = filter_bar(
            state,
            key_prefix,
            &facets,
            filters,
            shown,
            all.len(),
            outer_w,
        );
        let bar_h = fixed_h(&bar);
        out.push(
            col()
                .size(Size::Fixed(outer_w), Size::Fixed(bar_h + 20.0 + list_h))
                .child(bar)
                .child(blank(20.0))
                .child(list),
        );
    }
    out
}

fn fixed_h(el: &El) -> f32 {
    match el.style.height {
        Size::Fixed(h) => h,
        _ => 0.0,
    }
}

fn fixed_w(el: &El) -> f32 {
    match el.style.width {
        Size::Fixed(w) => w,
        _ => 0.0,
    }
}

// ---- heading, file actions, banners ------------------------------------------------------

fn button_w(label: &str) -> f32 {
    (text_width_px(label, 14.0, true) + 32.0).ceil().max(56.0)
}

/// The shortcut-priority card at the top: who handles a chord both the app and a terminal use.
fn policy_card(state: &State, outer_w: f32, kp: &str) -> El {
    let content_w = outer_w - 42.0;
    let cols = SettingsCols {
        stacked: content_w < 214.0 + 12.0 + 8.0 + 180.0,
        content_w,
        label_w: (content_w - 214.0 - 20.0).max(120.0),
        small: true,
    };
    let policy = state
        .settings_ui()
        .workflow()
        .terminal_shortcut_policy
        .as_str();
    let options = [
        (
            "settings_b.shortcuts.lumen_first",
            "settings.shortcuts.policy.lumen",
            policy == "app-first",
            "app-first",
        ),
        (
            "settings_b.shortcuts.terminal_first",
            "settings.shortcuts.policy.terminal",
            policy == "terminal-first",
            "terminal-first",
        ),
    ];
    let policy_row = settings_select_row(
        state,
        cols,
        "settings_b.shortcuts.terminal_shortcuts",
        "settings_b.shortcuts.terminal_shortcuts_desc",
        &options,
        "terminal_shortcut_policy",
        kp,
        State::settings_set_terminal_shortcut_policy,
    );
    let inner_h = match policy_row.style.height {
        Size::Fixed(h) => h,
        _ => 59.0,
    };
    row()
        .size(Size::Fixed(outer_w), Size::Fixed(inner_h + 2.0))
        .fill(t().card)
        .border(over(t().border, t().card), 1.0)
        .radius(CARD_RADIUS_PX)
        .padding(Edges::xy(CARD_PAD_X_PX, 1.0))
        .child(policy_row)
}

fn file_actions(state: &State, kp: &str) -> (El, f32) {
    let id = "shortcut_file_actions";
    let title = tr("settings_b.shortcuts.file_actions");
    let width = (text_width_px(&title, 14.0, true) + 48.0).ceil().max(120.0);
    let open = state.settings_ui().open_select() == Some(id);
    let trigger = select::button(
        state,
        &select::trigger_key(kp, id),
        &title,
        &title,
        width,
        open,
    )
    .on_press(move |s: &mut State| s.settings_toggle_select(id));
    if open {
        let entries = vec![
            Entry {
                label: tr("settings.reload_shortcuts_from_file"),
                key: format!("{kp}settings.shortcuts.menu.reload"),
                selected: false,
                action: Arc::new(|s: &mut State| s.reload_shortcuts()),
            },
            Entry {
                label: tr("settings.export_keybindings_to_file"),
                key: format!("{kp}settings.shortcuts.menu.export"),
                selected: false,
                action: Arc::new(|s: &mut State| s.export_shortcuts()),
            },
            Entry {
                label: tr("settings.reset_all_shortcuts_to_defaults"),
                key: format!("{kp}settings.shortcuts.menu.reset"),
                selected: false,
                action: Arc::new(|s: &mut State| s.ask_reset_all_shortcuts()),
            },
        ];
        select::open_panel(state, kp, id, &title, width, entries);
    }
    (trigger, width)
}

/// The sentence about customising, with the file actions beside it.
fn heading_row(state: &State, outer_w: f32, kp: &str) -> El {
    let (trigger, trigger_w) = file_actions(state, kp);
    let text = fmt(
        "settings.shortcuts_customize_desc",
        &[("file", &state.shortcuts_file())],
    );
    let text_w = (outer_w - trigger_w - 16.0).max(160.0);
    let lines = wrap_to_width(&text, DESC_FS_PX, text_w, false);
    let text_h = lines.len() as f32 * DESC_LINE_H_PX;
    let mut block = col().size(Size::Fixed(text_w), Size::Fixed(text_h));
    for line in &lines {
        block = block.child(fixed_label(line, DESC_FS_PX, muted(), DESC_LINE_H_PX));
    }
    row()
        .key(format!("{kp}settings.shortcuts.heading"))
        .role("group")
        .label(tr("settings.keyboard_shortcuts"))
        .size(Size::Fixed(outer_w), Size::Fixed(text_h.max(BUTTON_H)))
        .align(Align::Center)
        .child(block)
        .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
        .child(trigger)
}

fn edges4(l: f32, t: f32, r: f32, b: f32) -> Edges {
    crate::view::theme::edges(l, t, r, b)
}

fn problem_row(problem: &str, outer_w: f32) -> El {
    let lines = wrap_to_width(problem, FS_SMALL, (outer_w - 8.0).max(120.0), false);
    let height = lines.len() as f32 * 16.0 + 16.0;
    let mut out = col()
        .size(Size::Fixed(outer_w), Size::Fixed(height))
        .justify(Justify::Center);
    for line in lines {
        out = out.child(El::text(line, FS_SMALL, red()).size(Size::Grow(1.0), Size::Fixed(16.0)));
    }
    out
}

/// Confirmation under the heading before every shortcut returns to its default.
fn reset_bar(state: &State, outer_w: f32, kp: &str) -> El {
    let changed = state
        .shortcut_groups()
        .iter()
        .flat_map(|group| group.rows.iter())
        .filter(|row| row.modified)
        .count();
    let text = fmt(
        "a11y_i18n.plural.settings.shortcuts_reset_all_confirm",
        &[("n", &changed.to_string())],
    );
    let cancel = tr("common.cancel");
    let confirm = tr("settings.reset_all");
    let (cancel_w, confirm_w) = (button_w(&cancel), button_w(&confirm));
    let buttons_w = cancel_w + confirm_w + CONTROL_GAP;
    let text_w = (outer_w - buttons_w - 16.0 - 24.0).max(120.0);
    let lines = wrap_to_width(&text, 14.0, text_w, false);
    let h = (lines.len() as f32 * 20.0).max(BUTTON_H) + 24.0;
    let mut label = col()
        .size(Size::Fixed(text_w), Size::Fixed(lines.len() as f32 * 20.0))
        .justify(Justify::Center);
    for line in &lines {
        label = label.child(fixed_label(line, 14.0, fg_text(), 20.0));
    }
    let buttons = row()
        .size(Size::Fixed(buttons_w), Size::Fixed(BUTTON_H))
        .gap(CONTROL_GAP)
        .child(
            outline_button(
                state,
                &cancel,
                &format!("{kp}settings.shortcuts.reset_cancel"),
                cancel_w,
            )
            .on_press(|s: &mut State| s.cancel_reset_all_shortcuts()),
        )
        .child(
            outline_button(
                state,
                &confirm,
                &format!("{kp}settings.shortcuts.reset_confirm"),
                confirm_w,
            )
            .on_press(|s: &mut State| s.reset_all_shortcuts()),
        );
    col()
        .size(Size::Fixed(outer_w), Size::Fixed(h + 12.0))
        .child(blank(12.0))
        .child(
            row()
                .key(format!("{kp}settings.shortcuts.reset_bar"))
                .role("group")
                .label(tr("settings.shortcuts_reset_shortcuts"))
                .size(Size::Fixed(outer_w), Size::Fixed(h))
                .padding(edges4(12.0, 12.0, 12.0, 12.0))
                .gap(16.0)
                .align(Align::Center)
                .fill(t().card)
                .border(red(), 1.0)
                .radius(RADIUS_MD)
                .child(label)
                .child(row().size(Size::Grow(1.0), Size::Fixed(1.0)))
                .child(buttons),
        )
}

// ---- filter panel ------------------------------------------------------------------------

fn small_caps_label(text: &str) -> El {
    let shown = tr(text).to_uppercase();
    El::text(shown.clone(), FS_TINY, muted())
        .semibold()
        .size(Size::Grow(1.0), Size::Fixed(16.0))
}

/// `Find shortcuts  n/m` over the search field.
fn search_block(state: &State, kp: &str, width: f32, shown: usize, total: usize) -> El {
    let label = tr("settings.shortcuts_find_shortcuts");
    let counter = format!("{shown}/{total}");
    col()
        .size(Size::Fixed(width), Size::Fixed(16.0 + 8.0 + 32.0))
        .gap(8.0)
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(16.0))
                .align(Align::Center)
                .child(
                    El::text(label, FS_SMALL, fg_text())
                        .medium()
                        .size(Size::Grow(1.0), Size::Fixed(16.0)),
                )
                .child(fixed_label(&counter, 11.0, muted(), 16.0)),
        )
        .child(text_field_sized(
            state,
            kp,
            SettingsField::ShortcutSearch,
            "settings.shortcuts_search_command_or_keys",
            width,
            32.0,
            14.0,
        ))
}

/// One filter item: label left, count right; the chosen one is filled.
#[allow(
    clippy::too_many_arguments,
    reason = "view builder: each argument is one independent layout input"
)]
fn facet_item(
    state: &State,
    key: String,
    label: &str,
    count: usize,
    selected: bool,
    width: f32,
    height: f32,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let hovered = is_hovered(state, &key);
    let color = if selected {
        t().accent_foreground
    } else if hovered {
        fg_text()
    } else {
        muted()
    };
    let count_text = count.to_string();
    let count_w = text_width_px(&count_text, 11.0, false) + 1.0;
    let shown = fit_text(
        label,
        FS_SMALL,
        (width - 16.0 - count_w - 8.0).max(24.0),
        selected,
    );
    let name = El::text(shown, FS_SMALL, color).size(Size::Grow(1.0), Size::Fixed(16.0));
    crate::view::widgets::press::Pressable::new(key, format!("{label} {count}"))
        .rest(if selected {
            t().accent
        } else if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(height))
                .padding(edges4(8.0, 0.0, 8.0, 0.0))
                .gap(8.0)
                .align(Align::Center)
                .radius(RADIUS_SM)
                .child(if selected { name.medium() } else { name })
                .child(
                    El::text(count_text, FS_TINY, color)
                        .size(Size::Fixed(count_w), Size::Fixed(16.0)),
                ),
            press,
        )
}

/// A titled list of filter items.
#[allow(
    clippy::too_many_arguments,
    reason = "view builder: each argument is one independent layout input"
)]
fn facet_list(
    state: &State,
    kp: &str,
    slug: &str,
    title: &str,
    items: &[(String, usize)],
    chosen: usize,
    width: f32,
    item_h: f32,
    gap: f32,
    setter: fn(&mut State, usize),
) -> El {
    let mut list = col().size(
        Size::Fixed(width),
        Size::Fixed(
            16.0 + 8.0 + items.len() as f32 * item_h + items.len().saturating_sub(1) as f32 * gap,
        ),
    );
    list = list.child(small_caps_label(title)).child(blank(8.0));
    for (index, (label, n)) in items.iter().enumerate() {
        if index > 0 && gap > 0.0 {
            list = list.child(blank(gap));
        }
        let key = if slug == "filter" {
            const STATUS_KEYS: [&str; 4] = ["all", "modified", "unassigned", "conflicts"];
            format!(
                "{kp}settings.shortcuts.filter.{}",
                STATUS_KEYS.get(index).copied().unwrap_or("all")
            )
        } else {
            format!("{kp}settings.shortcuts.{slug}.{index}")
        };
        list = list.child(facet_item(
            state,
            key,
            label,
            *n,
            index == chosen,
            width,
            item_h,
            move |s: &mut State| setter(s, index),
        ));
    }
    list
}

fn rail(
    state: &State,
    kp: &str,
    facets: &Facets,
    filters: Filters<'_>,
    shown: usize,
    total: usize,
) -> El {
    let search = search_block(state, kp, RAIL_W, shown, total);
    let status = facet_list(
        state,
        kp,
        "filter",
        "forge.tasks.col.status",
        &facets.status,
        filters.status,
        RAIL_W,
        STATUS_ITEM_H,
        4.0,
        State::set_shortcut_filter,
    );
    let category = facet_list(
        state,
        kp,
        "category",
        "settings.shortcuts_category",
        &facets.category,
        filters.category,
        RAIL_W,
        FACET_ITEM_H,
        0.0,
        State::set_shortcut_category,
    );
    let scope = facet_list(
        state,
        kp,
        "scope",
        "settings.shortcuts_scope",
        &facets.scope,
        filters.scope,
        RAIL_W,
        FACET_ITEM_H,
        0.0,
        State::set_shortcut_scope,
    );
    let height = fixed_h(&search)
        + 20.0
        + fixed_h(&status)
        + 20.0
        + fixed_h(&category)
        + 20.0
        + fixed_h(&scope);
    col()
        .key(format!("{kp}settings.shortcuts.rail"))
        .role("group")
        .label(tr("settings.shortcuts_filter_label"))
        .size(Size::Fixed(RAIL_W), Size::Fixed(height))
        .child(search)
        .child(blank(20.0))
        .child(status)
        .child(blank(20.0))
        .child(category)
        .child(blank(20.0))
        .child(scope)
}

/// One facet as a select (narrow layout).
#[allow(
    clippy::too_many_arguments,
    reason = "view builder: each argument is one independent layout input"
)]
fn facet_select(
    state: &State,
    kp: &str,
    id: &'static str,
    title: &str,
    items: &[(String, usize)],
    chosen: usize,
    width: f32,
    setter: fn(&mut State, usize),
) -> El {
    let open = state.settings_ui().open_select() == Some(id);
    let (label, n) = items.get(chosen).cloned().unwrap_or_default();
    let shown = format!("{label} {n}");
    if open {
        let entries = items
            .iter()
            .enumerate()
            .map(|(index, (name, n))| Entry {
                label: format!("{name} {n}"),
                key: format!("{kp}settings.shortcuts.{id}.opt.{index}"),
                selected: index == chosen,
                action: Arc::new(move |s: &mut State| setter(s, index)),
            })
            .collect();
        select::open_panel(state, kp, id, title, width, entries);
    }
    select::trigger(state, kp, id, title, &shown, width, open)
}

fn filter_bar(
    state: &State,
    kp: &str,
    facets: &Facets,
    filters: Filters<'_>,
    shown: usize,
    total: usize,
    outer_w: f32,
) -> El {
    let search = search_block(state, kp, outer_w, shown, total);
    let width = ((outer_w - 2.0 * 8.0) / 3.0).floor();
    let selects = row()
        .size(Size::Fixed(outer_w), Size::Fixed(select::TRIGGER_H))
        .gap(8.0)
        .child(facet_select(
            state,
            kp,
            "shortcut-status",
            &tr("forge.tasks.col.status"),
            &facets.status,
            filters.status,
            width,
            State::set_shortcut_filter,
        ))
        .child(facet_select(
            state,
            kp,
            "shortcut-category",
            &tr("settings.shortcuts_category"),
            &facets.category,
            filters.category,
            width,
            State::set_shortcut_category,
        ))
        .child(facet_select(
            state,
            kp,
            "shortcut-scope",
            &tr("settings.shortcuts_scope"),
            &facets.scope,
            filters.scope,
            width,
            State::set_shortcut_scope,
        ));
    col()
        .key(format!("{kp}settings.shortcuts.filters"))
        .size(
            Size::Fixed(outer_w),
            Size::Fixed(fixed_h(&search) + 12.0 + select::TRIGGER_H),
        )
        .child(search)
        .child(blank(12.0))
        .child(selects)
}

// ---- list --------------------------------------------------------------------------------

/// The category cards after filtering, and their total height.
fn list_column(
    state: &State,
    kp: &str,
    groups: &[&ShortcutGroup],
    filters: Filters<'_>,
    width: f32,
) -> (El, f32) {
    let inner_w = width - 2.0 * CARD_PAD_X_PX;
    let mut column = col().size(Size::Fixed(width), Size::Fixed(0.0));
    let mut height = 0.0_f32;
    let mut any = false;
    for group in groups {
        let rows: Vec<&ShortcutRow> = group
            .rows
            .iter()
            .filter(|row| passes(row, filters, Facet::None))
            .collect();
        if rows.is_empty() {
            continue;
        }
        any = true;
        let title = tr(group.title);
        let slug = crate::view::text::slug(group.title);
        let mut card = crate::view::widgets::group_card(
            format!("{kp}settings.shortcuts.card.{slug}"),
            &title,
            width,
            0.0,
        )
        .padding(Edges::xy(CARD_PAD_X_PX, 1.0));
        let mut card_h = 2.0;
        for (index, shortcut) in rows.iter().enumerate() {
            // Ruled like the rows of every other settings card: a tall row otherwise floats.
            if index > 0 {
                card = card.child(crate::view::widgets::hairline(
                    crate::view::theme::divider(),
                    1.0,
                ));
                card_h += 1.0;
            }
            let el = shortcut_row(state, shortcut, inner_w, kp);
            card_h += fixed_h(&el);
            card = card.child(el);
        }
        card = card.size(Size::Fixed(width), Size::Fixed(card_h));
        column = column
            .child(
                row()
                    .heading(2)
                    .label(title.clone())
                    .size(Size::Grow(1.0), Size::Fixed(GROUP_HEADING_H_PX))
                    .align(Align::Center)
                    .child(fixed_label_semibold(
                        &title,
                        GROUP_HEADING_FS_PX,
                        fg_text(),
                        GROUP_HEADING_H_PX,
                    )),
            )
            .child(blank(GROUP_GAP_PX))
            .child(card)
            .child(blank(GROUP_SPACING_PX));
        height += GROUP_HEADING_H_PX + GROUP_GAP_PX + card_h + GROUP_SPACING_PX;
    }
    if !any {
        let text = tr("settings.shortcuts_no_match");
        let border = control_border();
        let dashed = wash(border, (f32::from(border.a) * 0.7).round() as u8);
        let box_el = col()
            .size(Size::Fixed(width), Size::Fixed(40.0))
            .center()
            .radius(RADIUS_SM)
            .padding(edges4(8.0, 8.0, 8.0, 8.0))
            .child(fixed_label(&text, FS_SMALL, muted(), 16.0))
            .child(crate::view::widgets::dashed_outline(
                width, 40.0, 6.0, 1.0, dashed,
            ));
        column = column.child(box_el);
        height = 40.0;
    }
    (column.size(Size::Fixed(width), Size::Fixed(height)), height)
}

// ---- row ---------------------------------------------------------------------------------

fn caps_width(parts: &[String]) -> f32 {
    parts
        .iter()
        .map(|label| (text_width_px(label, FS_SMALL, false).ceil() + 15.0).max(24.0))
        .sum::<f32>()
        + 4.0 * parts.len().saturating_sub(1) as f32
}

fn caps(parts: &[String]) -> Vec<El> {
    parts
        .iter()
        .map(|label| key_cap(label, KeyStyle::shortcut_list(CAP_H)))
        .collect()
}

/// The clickable chord: key caps, or "Press keys..." while it records.
fn recorder(state: &State, shortcut: &ShortcutRow, slot: usize, key: &str, recording: bool) -> El {
    let id = shortcut.id;
    let name = tr(shortcut.title);
    if recording {
        let label = tr("settings.press_keys");
        let width = text_width_px(&label, FS_SMALL, false) + 24.0;
        return crate::view::widgets::press::Pressable::new(
            key,
            fmt(
                "settings.press_shortcut_keys_for_name_escape_cancels",
                &[("name", &name)],
            ),
        )
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(RECORDER_H))
        .center()
        .fill(t().accent)
        .border(t().ring, 1.0)
        .radius(RADIUS_MD)
        .child(El::text(label.clone(), FS_SMALL, fg_text()).size(
            Size::Fixed(text_width_px(&label, FS_SMALL, false) + 1.0),
            Size::Fixed(16.0),
        ));
    }
    let parts = &shortcut.parts[slot];
    let width = caps_width(parts) + 12.0;
    let hovered = is_hovered(state, key);
    crate::view::widgets::press::Pressable::new(
        key,
        fmt(
            "settings.change_shortcut_for_name_shortcut",
            &[("name", &name), ("shortcut", &shortcut.chords[slot])],
        ),
    )
    .rest(if hovered {
        t().accent
    } else {
        Color::TRANSPARENT
    })
    .build(
        row()
            .size(Size::Fixed(width), Size::Fixed(RECORDER_H))
            .align(Align::Center)
            .justify(Justify::Center)
            .gap(4.0)
            .radius(RADIUS_MD)
            .children(caps(parts)),
        move |s: &mut State| s.start_shortcut_recording(id, slot),
    )
}

/// Pill with a short text (`rounded-full border px-2 text-[11px]`), optionally led by an icon.
fn chip(text: &str, icon: Option<&'static str>, color: Color) -> El {
    let text_w = text_width_px(text, 11.0, false).ceil() + 1.0;
    let icon_w = if icon.is_some() { 12.0 + 4.0 } else { 0.0 };
    let mut chip = row()
        .size(Size::Fixed(text_w + icon_w + 16.0), Size::Fixed(CHIP_H))
        .padding(edges4(8.0, 0.0, 8.0, 0.0))
        .gap(4.0)
        .align(Align::Center)
        .border(over(t().border, t().card), 1.0)
        .radius(CHIP_H / 2.0);
    if let Some(svg) = icon {
        chip = chip.child(El::icon(svg, ICON_SM, color));
    }
    chip.child(El::text(text, FS_TINY, color).size(Size::Fixed(text_w), Size::Fixed(16.0)))
}

/// The per-row menu button; its list (edit, add, reset, disable, remove) opens under it.
fn menu_button(state: &State, kp: &str, shortcut: &ShortcutRow) -> El {
    let id = shortcut.id;
    let key = select::trigger_key(kp, id);
    let open = state.settings_ui().open_select() == Some(id);
    let hovered = is_hovered(state, &key);
    let row_prefix = format!("{kp}settings.shortcut.{id}.");
    let focus_within = state
        .keyboard_focused_key()
        .is_some_and(|focused| focused.starts_with(&row_prefix));
    let lit = open || hovered || focus_within;
    let title = fmt(
        "settings.shortcuts_actions_for",
        &[("name", &tr(shortcut.title))],
    );
    if open {
        select::open_panel(state, kp, id, &title, 24.0, menu_entries(kp, shortcut));
    }
    crate::view::widgets::controls::icon_button(
        state,
        IconButtonSpec::new(&key, &title, ELLIPSIS)
            .icon_size(ICON_MD)
            .ink(if lit { fg_text() } else { dim() })
            .fill(if lit { t().accent } else { Color::TRANSPARENT })
            .radius(RADIUS_MD),
        move |s: &mut State| s.settings_toggle_select(id),
    )
}

fn menu_entries(kp: &str, shortcut: &ShortcutRow) -> Vec<Entry> {
    let id = shortcut.id;
    let count = shortcut.chords.len();
    let mut entries: Vec<Entry> = Vec::new();
    let mut add = |slug: String, label: String, action: Arc<dyn Fn(&mut State) + Send + Sync>| {
        entries.push(Entry {
            key: format!("{kp}settings.shortcut.{id}.menu.{slug}"),
            label,
            selected: false,
            action,
        });
    };
    for (slot, chord) in shortcut.chords.iter().enumerate() {
        let label = if count > 1 {
            fmt("settings.shortcuts_edit_chord", &[("chord", chord)])
        } else {
            tr("settings.shortcuts_edit_shortcut")
        };
        add(
            format!("edit.{slot}"),
            label,
            Arc::new(move |s: &mut State| s.start_shortcut_recording(id, slot)),
        );
    }
    add(
        "add".to_owned(),
        if count == 0 {
            tr("settings.shortcuts_add_shortcut")
        } else {
            tr("settings.shortcuts_add_another_shortcut")
        },
        Arc::new(move |s: &mut State| s.start_shortcut_recording(id, count)),
    );
    if shortcut.modified {
        add(
            "reset".to_owned(),
            tr("settings.shortcuts_reset_to_default"),
            Arc::new(move |s: &mut State| s.reset_shortcut(id)),
        );
    }
    if count > 0 {
        add(
            "disable".to_owned(),
            tr("settings.shortcuts_disable_shortcut"),
            Arc::new(move |s: &mut State| s.disable_shortcut(id)),
        );
    } else if shortcut.restorable {
        add(
            "enable".to_owned(),
            tr("settings.shortcuts_enable_shortcut"),
            Arc::new(move |s: &mut State| s.enable_shortcut(id)),
        );
    }
    if count > 1 {
        for (slot, chord) in shortcut.chords.iter().enumerate() {
            add(
                format!("remove.{slot}"),
                fmt("settings.shortcuts_remove_chord", &[("chord", chord)]),
                Arc::new(move |s: &mut State| s.remove_shortcut(id, slot)),
            );
        }
    }
    entries
}

/// Splits `controls` into lines no wider than `max_w`; a control wider than that gets its own.
fn wrap_controls(controls: Vec<El>, max_w: f32) -> Vec<Vec<El>> {
    let mut lines: Vec<Vec<El>> = Vec::new();
    let mut line_w = 0.0_f32;
    for el in controls {
        let width = fixed_w(&el);
        match lines.last_mut() {
            Some(line) if line_w + CONTROL_GAP + width <= max_w => {
                line_w += CONTROL_GAP + width;
                line.push(el);
            }
            _ => {
                line_w = width;
                lines.push(vec![el]);
            }
        }
    }
    lines
}

/// Right-aligned chord controls, wrapped to `width`. Returns the block and its height.
fn controls_block(controls: Vec<El>, width: f32) -> (El, f32) {
    let lines = wrap_controls(controls, width);
    let height =
        lines.len().max(1) as f32 * RECORDER_H + lines.len().saturating_sub(1) as f32 * CONTROL_GAP;
    let mut block = col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .gap(CONTROL_GAP);
    for line in lines {
        block = block.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(RECORDER_H))
                .gap(CONTROL_GAP)
                .align(Align::Center)
                .justify(Justify::End)
                .children(line),
        );
    }
    (block, height)
}

/// Text of the line under a row: the conflict prompt, an error, the recorder hint or a clash note.
fn hint_text(shortcut: &ShortcutRow) -> Option<(String, Color)> {
    if let Some(pending) = &shortcut.pending {
        return Some((
            fmt(
                "settings.shortcuts_chord_used",
                &[("chord", &pending.chord), ("other", &tr(pending.other))],
            ),
            red(),
        ));
    }
    if shortcut.needs_modifier {
        let mods = if cfg!(target_os = "macos") {
            "\u{2318}, \u{2325}, \u{21e7}"
        } else {
            "Ctrl, Alt, Shift"
        };
        return Some((
            crate::view::i18n::tr_args(
                "a11y_i18n.josa.shortcuts_needs_modifier",
                &[("mods", crate::state::i18n::Arg::Str(mods))],
            ),
            red(),
        ));
    }
    if let Some(error) = &shortcut.error {
        let message = translate_error(error);
        if shortcut.recording.is_some() {
            return Some((
                format!(
                    "{} {}",
                    message,
                    tr("fixup.settings.shortcuts_recording_retry")
                ),
                red(),
            ));
        }
        return Some((message, red()));
    }
    if shortcut.recording.is_some() {
        let mods = if cfg!(target_os = "macos") {
            "\u{21e7}\u{21e7}"
        } else {
            "Shift Shift" // i18n-ignore
        };
        return Some((
            crate::view::i18n::tr_args(
                "fixup.settings.shortcuts_recording_hint",
                &[("mods", crate::state::i18n::Arg::Str(mods))],
            ),
            muted(),
        ));
    }
    if shortcut.conflict && !shortcut.clashes.is_empty() {
        let names = shortcut
            .clashes
            .iter()
            .map(|title| tr(title))
            .collect::<Vec<_>>()
            .join(", ");
        return Some((
            fmt("settings.shortcuts_shares_chord", &[("names", &names)]),
            red(),
        ));
    }
    None
}

/// The keymap's English refusal ("X is already used by Y") in the page language.
fn translate_error(error: &str) -> String {
    if let Some((chord, other)) = error.split_once(" is already used by ") {
        return fmt(
            "settings.shortcuts_chord_used",
            &[("chord", chord), ("other", &tr(other))],
        );
    }
    tr(error)
}

/// The Swap, Reassign and Cancel buttons of a pending conflict.
fn conflict_buttons(state: &State, kp: &str, id: &str, pending: &ShortcutConflict) -> El {
    let mut buttons: Vec<El> = Vec::new();
    let mut add = |label: String, slug: &str, press: Arc<dyn Fn(&mut State) + Send + Sync>| {
        let width = (text_width_px(&label, FS_SMALL, false).ceil() + 24.0).max(46.0);
        buttons.push(
            small_button(
                state,
                &label,
                &format!("{kp}settings.shortcut.{id}.{slug}"),
                width,
            )
            .on_press(move |s: &mut State| press(s)),
        );
    };
    if pending.can_swap {
        add(
            tr("settings.shortcuts_swap"),
            "swap",
            Arc::new(|s: &mut State| s.resolve_shortcut_conflict(true)),
        );
    }
    add(
        tr("settings.shortcuts_reassign"),
        "reassign",
        Arc::new(|s: &mut State| s.resolve_shortcut_conflict(false)),
    );
    add(
        tr("common.cancel"),
        "dismiss",
        Arc::new(|s: &mut State| s.cancel_shortcut_recording()),
    );
    row()
        .size(Size::Grow(1.0), Size::Fixed(24.0))
        .gap(CONTROL_GAP)
        .align(Align::Center)
        .children(buttons)
}

const TITLE_KEYS_GAP: f32 = 12.0;
/// The narrowest a title may get before the chords move under it.
const MIN_INLINE_TITLE_W: f32 = 180.0;

/// The action's title, wrapped at `width`, and the height it takes.
fn title_block(text: &str, width: f32, disabled: bool) -> (El, f32) {
    let lines = wrap_to_width(text, TITLE_FS_PX, width, false);
    let height = lines.len() as f32 * TITLE_LINE_H_PX;
    let mut title = col().size(Size::Fixed(width), Size::Fixed(height));
    for line in lines {
        // The box is the line's own width: a title that ends in an ellipsis is not a cut one.
        let line_w = (text_width_px(&line, TITLE_FS_PX, false) + 1.0).min(width);
        title = title.child(
            El::text(
                line,
                TITLE_FS_PX,
                if disabled { muted() } else { fg_body() },
            )
            .size(Size::Fixed(line_w), Size::Fixed(TITLE_LINE_H_PX)),
        );
    }
    (title, height)
}

/// One action row, `inner_w` wide (inside its card): title, chip line, chords.
pub(in crate::view) fn shortcut_row(
    state: &State,
    shortcut: &ShortcutRow,
    inner_w: f32,
    kp: &str,
) -> El {
    let id = shortcut.id;
    let slug = |part: &str| format!("{kp}settings.shortcut.{id}.{part}");
    let editing = shortcut.recording;
    let count = shortcut.chords.len();
    let disabled = shortcut.modified && count == 0;
    let title_text = tr(shortcut.title);

    // Chip line: scope chip, state chips, then the description.
    let mut chips = row()
        .size(Size::Fixed(inner_w), Size::Fixed(CHIP_H))
        .gap(6.0)
        .align(Align::Center);
    let mut used = 0.0_f32;
    let push_chip = |chips: El, used: &mut f32, el: El| -> El {
        *used += fixed_w(&el) + 6.0;
        chips.child(el)
    };
    let terminal_icon = crate::icons::svg(crate::icons::AppIcon::Terminal);
    let scope_icon = (shortcut.category == ShortcutCategory::Terminal).then_some(terminal_icon);
    chips = push_chip(
        chips,
        &mut used,
        chip(&tr(shortcut.scope.title()), scope_icon, muted()),
    );
    if shortcut.fixed {
        chips = push_chip(
            chips,
            &mut used,
            chip(&tr("settings.shortcuts_built_in"), None, muted()),
        );
    }
    if disabled {
        chips = push_chip(
            chips,
            &mut used,
            chip(&tr("settings.disabled_2"), None, muted()),
        );
    } else if shortcut.modified {
        chips = push_chip(
            chips,
            &mut used,
            chip(&tr("settings.shortcuts_filter_modified"), None, fg_text()),
        );
    }
    let desc = fit_text(
        &description(shortcut),
        11.0,
        (inner_w - used).max(0.0),
        false,
    );
    // The "Anywhere" chip already says what "Global shortcut" would.
    let repeats_scope =
        shortcut.scope == ShortcutScope::Global && shortcut.category == ShortcutCategory::Global;
    if inner_w - used > 48.0 && !repeats_scope {
        chips =
            chips.child(El::text(desc, FS_TINY, dim()).size(Size::Grow(1.0), Size::Fixed(16.0)));
    }

    // Chord controls.
    let mut controls: Vec<El> = Vec::new();
    if shortcut.fixed {
        for parts in &shortcut.parts {
            controls.push(
                row()
                    .size(Size::Fixed(caps_width(parts)), Size::Fixed(CAP_H))
                    .gap(4.0)
                    .align(Align::Center)
                    .children(caps(parts)),
            );
        }
    } else {
        controls.push(menu_button(state, kp, shortcut));
        for slot in 0..count {
            controls.push(recorder(
                state,
                shortcut,
                slot,
                &slug(&slot.to_string()),
                editing == Some(slot),
            ));
        }
        match editing {
            Some(slot) if slot >= count => {
                controls.push(recorder(state, shortcut, slot, &slug("new"), true));
            }
            None if count == 0 => {
                let label = tr(if shortcut.modified {
                    "settings.disabled_2"
                } else {
                    "settings.unassigned"
                });
                let width = text_width_px(&label, FS_SMALL, false) + 1.0;
                controls.push(
                    El::text(label, FS_SMALL, dim()).size(Size::Fixed(width), Size::Fixed(16.0)),
                );
            }
            _ => {}
        }
        if editing.is_none() && count == 0 && shortcut.restorable {
            let label = tr("settings.shortcuts_enable_shortcut");
            let width = (text_width_px(&label, FS_SMALL, false).ceil() + 24.0).max(46.0);
            controls.push(
                small_button(state, &label, &slug("enable"), width)
                    .label(format!("{label} {title_text}"))
                    .on_press(move |s: &mut State| s.enable_shortcut(id)),
            );
        }
        if editing.is_none() {
            if count == 0 {
                let icon = crate::icons::svg(crate::icons::AppIcon::Plus);
                controls.push(crate::view::widgets::controls::icon_button(
                    state,
                    IconButtonSpec::new(
                        &slug("add"),
                        &fmt("settings.add_shortcut_for_name", &[("name", &title_text)]),
                        icon,
                    )
                    .icon_size(ICON_SM)
                    .ink(muted())
                    .fill(if is_hovered(state, &slug("add")) {
                        t().accent
                    } else {
                        Color::TRANSPARENT
                    })
                    .radius(RADIUS_MD),
                    move |s: &mut State| s.start_shortcut_recording(id, count),
                ));
            }
        } else if shortcut.pending.is_none() {
            // A pending conflict brings its own Cancel beside Swap and Reassign.
            let label = tr("common.cancel");
            let width = (text_width_px(&label, FS_SMALL, false).ceil() + 24.0).max(46.0);
            controls.push(
                small_button(state, &label, &slug("cancel"), width)
                    .label(fmt(
                        "settings.cancel_recording_for_name",
                        &[("name", &title_text)],
                    ))
                    .on_press(|s: &mut State| s.cancel_shortcut_recording()),
            );
        }
    }
    // The chords sit on the title line while the title keeps room beside them; a long chord
    // list, a recorder or a narrow pane puts them on their own line.
    let controls_w = controls.iter().map(fixed_w).sum::<f32>()
        + CONTROL_GAP * controls.len().saturating_sub(1) as f32;
    let title_w = inner_w - controls_w - TITLE_KEYS_GAP;
    let inline = editing.is_none() && title_w >= MIN_INLINE_TITLE_W;
    let (block, block_h) = controls_block(controls, if inline { controls_w } else { inner_w });
    let (title, title_h) = if inline {
        title_block(&title_text, title_w, disabled)
    } else {
        title_block(&title_text, inner_w, disabled)
    };
    let head_h = if inline {
        title_h.max(block_h)
    } else {
        title_h
    };

    // Hint under the chords: conflict prompt, refusal, recorder hint, clash note.
    let hint = hint_text(shortcut);
    let hint_lines: Vec<String> = hint
        .as_ref()
        .map(|(text, _)| wrap_to_width(text, FS_SMALL, inner_w, false))
        .unwrap_or_default();
    let hint_h = if hint.is_some() {
        6.0 + hint_lines.len() as f32 * HINT_LINE_H
            + if shortcut.pending.is_some() {
                6.0 + 24.0
            } else {
                0.0
            }
    } else {
        0.0
    };
    let height = ROW_PAD_TOP
        + head_h
        + TITLE_CHIP_GAP
        + CHIP_H
        + if inline { 0.0 } else { CHIP_KEYS_GAP + block_h }
        + hint_h
        + ROW_PAD_BOTTOM;
    let row_key = slug("row");
    let row_hovered = is_hovered(state, &row_key);
    let row_prefix = format!("{kp}settings.shortcut.{id}.");
    let row_focus = state
        .keyboard_focused_key()
        .is_some_and(|focused| focused.starts_with(&row_prefix));
    let mut out = col()
        .key(row_key)
        .size(Size::Fixed(inner_w), Size::Fixed(height))
        .radius(RADIUS_MD)
        .fill(if row_hovered || row_focus {
            let m = t().muted_foreground;
            wash(m, 22)
        } else {
            Color::TRANSPARENT
        })
        .fade_fill()
        .padding(edges4(0.0, ROW_PAD_TOP, 0.0, ROW_PAD_BOTTOM));
    out = if inline {
        out.child(
            row()
                .size(Size::Fixed(inner_w), Size::Fixed(head_h))
                .gap(TITLE_KEYS_GAP)
                .align(Align::Center)
                .child(title)
                .child(block),
        )
        .child(blank(TITLE_CHIP_GAP))
        .child(chips)
    } else {
        out.child(title)
            .child(blank(TITLE_CHIP_GAP))
            .child(chips)
            .child(blank(CHIP_KEYS_GAP))
            .child(block)
    };
    if let Some((_, color)) = hint {
        let mut text_block = col().size(
            Size::Fixed(inner_w),
            Size::Fixed(hint_lines.len() as f32 * HINT_LINE_H),
        );
        for line in hint_lines {
            text_block = text_block.child(
                El::text(line, FS_SMALL, color).size(Size::Grow(1.0), Size::Fixed(HINT_LINE_H)),
            );
        }
        out = out.child(blank(6.0)).child(text_block);
        if let Some(pending) = &shortcut.pending {
            out = out
                .child(blank(6.0))
                .child(conflict_buttons(state, kp, id, pending));
        }
    }
    out
}
