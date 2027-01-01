//! The category and status filters of the shortcuts list.

use super::*;
use crate::view::theme::SPACE_MD;
use crate::view::theme::{FS_CAPTION, LINE_H_SMALL};
use crate::view::theme::{CONTROL, CONTROL_COMPACT};
use crate::view::theme::FS_BODY;

/// Width of the filter panel, and the gap to the list.
pub(super) const RAIL_W: f32 = 256.0;

/// Height of a status item and its gap; category and scope items are denser.
pub(super) const STATUS_ITEM_H: f32 = CONTROL;

pub(super) const FACET_ITEM_H: f32 = CONTROL_COMPACT;

// ---- filters ---------------------------------------------------------------------------

/// What the pane filters by: the three facets and the typed query.
#[derive(Clone, Copy)]
pub(super) struct Filters<'a> {
    pub(super) status: usize,
    pub(super) category: usize,
    pub(super) scope: usize,
    pub(super) query: &'a str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Facet {
    None,
    Status,
    Category,
    Scope,
}

pub(super) fn category_index(category: ShortcutCategory) -> usize {
    ShortcutCategory::ALL
        .iter()
        .position(|c| *c == category)
        .map_or(0, |index| index + 1)
}

pub(super) fn scope_index(scope: ShortcutScope) -> usize {
    ShortcutScope::ALL
        .iter()
        .position(|s| *s == scope)
        .map_or(0, |index| index + 1)
}

pub(super) fn status_matches(row: &ShortcutRow, status: usize) -> bool {
    match status {
        1 => row.modified,
        2 => row.chords.is_empty(),
        3 => row.conflict,
        _ => true,
    }
}

/// The description line under a row title.
pub(super) fn description(row: &ShortcutRow) -> String {
    fmt(
        "settings.shortcuts_category_shortcut",
        &[("category", &tr(row.category.title()))],
    )
}

pub(super) fn query_matches(row: &ShortcutRow, query: &str) -> bool {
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
pub(super) fn passes(row: &ShortcutRow, filters: Filters<'_>, skip: Facet) -> bool {
    (skip == Facet::Status || status_matches(row, filters.status))
        && (skip == Facet::Category
            || filters.category == 0
            || category_index(row.category) == filters.category)
        && (skip == Facet::Scope || filters.scope == 0 || scope_index(row.scope) == filters.scope)
        && query_matches(row, filters.query)
}

pub(super) fn count(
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
pub(super) struct Facets {
    pub(super) status: Vec<(String, usize)>,
    pub(super) category: Vec<(String, usize)>,
    pub(super) scope: Vec<(String, usize)>,
}

pub(super) fn facets(rows: &[&ShortcutRow], filters: Filters<'_>) -> Facets {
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

// ---- filter panel ------------------------------------------------------------------------

pub(super) fn small_caps_label(text: &str) -> El {
    let shown = tr(text).to_uppercase();
    El::text(shown, FS_CAPTION, muted())
        .semibold()
        .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
}

/// `Find shortcuts  n/m` over the search field.
pub(super) fn search_block(state: &State, kp: &str, width: f32, shown: usize, total: usize) -> El {
    let label = tr("settings.shortcuts_find_shortcuts");
    let counter = format!("{shown}/{total}");
    col()
        .size(Size::Fixed(width), Size::Fixed(16.0 + 8.0 + 32.0))
        .gap(SPACE_MD)
        .child(
            row()
                .size(Size::Fixed(width), Size::Fixed(LINE_H_SMALL))
                .align(Align::Center)
                .child(
                    El::text(label, FS_SMALL, fg_text())
                        .medium()
                        .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
                )
                .child(fixed_label(&counter, FS_CAPTION, muted(), LINE_H_SMALL)),
        )
        .child(text_field_sized(
            state,
            kp,
            SettingsField::ShortcutSearch,
            "settings.shortcuts_search_command_or_keys",
            width,
            32.0,
            FS_BODY,
        ))
}

/// One filter item: label left, count right; the chosen one is filled.
#[allow(
    clippy::too_many_arguments,
    reason = "view builder: each argument is one independent layout input"
)]
pub(super) fn facet_item(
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
        t().text
    } else if hovered {
        fg_text()
    } else {
        muted()
    };
    let count_text = count.to_string();
    let count_w = text_width_px(&count_text, FS_CAPTION, false) + 1.0;
    let shown = fit_text(
        label,
        FS_SMALL,
        (width - 16.0 - count_w - 8.0).max(24.0),
        selected,
    );
    let name = El::text(shown, FS_SMALL, color).size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL));
    crate::view::widgets::press::Pressable::new(key, format!("{label} {count}"))
        .rest(if selected {
            t().selected
        } else if hovered {
            fg_u8(ALPHA_HOVER)
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(width), Size::Fixed(height))
                .padding(edges4(8.0, 0.0, 8.0, 0.0))
                .gap(SPACE_MD)
                .align(Align::Center)
                .radius(RADIUS_SM)
                .child(if selected { name.medium() } else { name })
                .child(
                    El::text(count_text, FS_CAPTION, color)
                        .size(Size::Fixed(count_w), Size::Fixed(LINE_H_SMALL)),
                ),
            press,
        )
}

/// A titled list of filter items.
#[allow(
    clippy::too_many_arguments,
    reason = "view builder: each argument is one independent layout input"
)]
pub(super) fn facet_list(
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

pub(super) fn rail(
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
pub(super) fn facet_select(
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
    let (label, _) = items.get(chosen).cloned().unwrap_or_default();
    // Three selects stand side by side, so each names its filter; the counts stay in the lists.
    let shown = fmt(
        "settings.shortcuts_filter_choice",
        &[("name", title), ("value", &label)],
    );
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

pub(super) fn filter_bar(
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
        .gap(SPACE_MD)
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
