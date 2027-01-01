//! The scope menu, search box and filter chips.

use super::*;
use crate::view::theme::{
    ALPHA_FAINT, CONTROL_COMPACT, FS_BODY, FS_CAPTION, FS_SMALL, ICON_MD, ICON_SM, LINE_H_BODY,
    LINE_H_SMALL, RADIUS_MD, RADIUS_SM, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS,
};

/// Label of the repository scope button.
pub(super) fn scope_label(state: &State) -> String {
    let tasks = state.forge_tasks();
    match &tasks.repo_filter {
        None => tr("forge.tasks.scope.all"),
        Some(list) => {
            if list.len() == 1 {
                state
                    .task_repos()
                    .into_iter()
                    .find(|repo| list.contains(&repo.path))
                    .map(|repo| repo.label)
                    .unwrap_or_else(|| tr("forge.tasks.scope.one"))
            } else if list.is_empty() {
                tr("forge.tasks.scope.none")
            } else {
                tr_args(
                    "a11y_i18n.plural.forge.tasks.scope.count",
                    &[("count", Arg::Usize(list.len()))],
                )
            }
        }
    }
}

/// The repository scope menu: every known repository toggles in or out; "All projects" resets.
pub(super) fn scope_menu(state: &State, main_w: f32, height: f32, key_prefix: &str) -> El {
    let tasks = state.forge_tasks();
    let repos = state.task_repos();
    let k = |name: &str| format!("{key_prefix}{name}");
    let width = 250.0_f32.min(main_w - 2.0 * GUTTER);
    let row_h = 28.0;
    let panel_h = (16.0 + row_h * (repos.len() as f32 + 1.0)).min(height - HEADER_H - 16.0);
    let mut panel = popover_surface(k("tasks.scope.panel"))
        .role("menu")
        .label(tr("forge.tasks.scope_aria"))
        .padding(Edges::all(SPACE_MD))
        .gap(0.0);
    let all_active = tasks.repo_filter.is_none();
    let all_key = k("tasks.scope.all");
    panel = panel.child(
        crate::view::widgets::press::Pressable::new(all_key.clone(), tr("forge.tasks.scope.all"))
            .rest(if is_hovered(state, &all_key) {
                ghost_hover_fill()
            } else if all_active {
                fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .checked(all_active)
                    .size(Size::Fixed(width - 16.0), Size::Fixed(row_h))
                    .radius(RADIUS_SM)
                    .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                    .gap(SPACE_SM)
                    .align(Align::Center)
                    .child(El::text(tr("forge.tasks.scope.all"), FS_SMALL, fg_text()))
                    .child(spacer())
                    .child(if all_active {
                        text_line("✓", FS_SMALL, fg_text(), LINE_H_SMALL)
                    } else {
                        row().size(Size::Fixed(1.0), Size::Fixed(1.0))
                    }),
                |s: &mut State| s.tasks_scope_all(),
            ),
    );
    for (index, repo) in repos.iter().enumerate() {
        let active = tasks
            .repo_filter
            .as_ref()
            .is_none_or(|list| list.contains(&repo.path));
        let key = k(&format!("tasks.scope.item.{index}"));
        let path = repo.path.clone();
        let shown = fit_text(&repo.label, FS_SMALL, width - 16.0 - 16.0 - 16.0, false);
        panel = panel.child(
            crate::view::widgets::press::Pressable::new(key.clone(), repo.label.clone())
                .rest(if is_hovered(state, &key) {
                    ghost_hover_fill()
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .checked(active)
                        .size(Size::Fixed(width - 16.0), Size::Fixed(row_h))
                        .radius(RADIUS_SM)
                        .padding(edges(SPACE_MD, 0.0, SPACE_MD, 0.0))
                        .gap(SPACE_SM)
                        .align(Align::Center)
                        .child(El::icon(FOLDER, ICON_MD, muted()))
                        .child(El::text(shown, FS_SMALL, fg_text()).size(
                            Size::Fixed(width - 16.0 - 16.0 - 16.0 - 19.0),
                            Size::Fixed(LINE_H_SMALL),
                        ))
                        .child(spacer())
                        .child(if active {
                            text_line("✓", FS_SMALL, fg_text(), LINE_H_SMALL)
                        } else {
                            row().size(Size::Fixed(1.0), Size::Fixed(1.0))
                        }),
                    move |s: &mut State| s.tasks_scope_toggle(&path),
                ),
        );
    }
    let switch_w = visible_task_providers(state).len() as f32 * 24.0;
    let x = (GUTTER + switch_w + 6.0 + 6.0).min((main_w - GUTTER - width).max(GUTTER));
    let y = HEADER_H - 2.0;
    let scrim = row()
        .key(k("tasks.scope.scrim"))
        .role("button")
        .label(tr("forge.tasks.scope_aria"))
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .on_press(|s: &mut State| s.close_tasks_scope());
    row()
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .layer(1)
        .child(scrim)
        .child(
            panel
                .size(Size::Fixed(width), Size::Fixed(panel_h))
                .clip()
                .absolute(x, y),
        )
}

/// The query box: search glyph, the query (or the text being typed) and a clear button.
pub(super) fn query_box(state: &State, key: &str, width: f32) -> El {
    let tasks = state.forge_tasks();
    let editing = tasks.query_draft.is_some();
    let text = tasks
        .query_draft
        .clone()
        .unwrap_or_else(|| tasks.parsed_query().serialize());
    let hovered = is_hovered(state, key);
    let show_hint = !editing && tasks.query == default_query(tasks.tab_kind());
    let hint_w = if show_hint {
        18.0 + 18.0 + 4.0 + 8.0
    } else {
        0.0
    };
    let room = (width - 10.0 - 14.0 - 8.0 - 8.0 - 24.0 - hint_w).max(40.0);
    let shown = if text.is_empty() {
        fit_text(&tr("forge.tasks.search_placeholder"), FS_BODY, room, false)
    } else if editing {
        // Keep the end of what is being typed in view.
        let mut tail = text.clone();
        while text_width_px(&tail, FS_BODY, false) > room - 2.0 && tail.chars().count() > 1 {
            tail.remove(0);
        }
        tail
    } else {
        fit_text(&text, FS_BODY, room, false)
    };
    let text_w = text_width_px(&shown, FS_BODY, false).ceil() + 1.0;
    let mut field = row()
        .key(key.to_owned())
        .role("text")
        .label(tr("forge.tasks.search_aria"))
        .focusable(true)
        .size(Size::Fixed(width), Size::Fixed(CONTROL_H))
        .border(
            if editing {
                t().ring
            } else if hovered {
                over(t().border_strong, t().surface)
            } else {
                over(divider(), t().surface)
            },
            1.0,
        )
        .fill(mix(fg_text(), t().surface, 2.0))
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, 0.0, SPACE_SM, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .on_press(|s: &mut State| s.tasks_query_focus())
        .child(El::icon(icons::svg(AppIcon::Search), ICON_MD, muted()))
        .child(
            El::text(
                shown,
                FS_BODY,
                if text.is_empty() { dim() } else { fg_text() },
            )
            .size(Size::Fixed(text_w), Size::Fixed(LINE_H_BODY)),
        );
    if editing {
        field = field.child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(LINE_H_SMALL))
                .fill(fg_text())
                .blink(),
        );
    }
    field = field.child(spacer());
    if !text.is_empty() {
        let clear_key = format!("{key}.clear");
        let clear_hover = is_hovered(state, &clear_key);
        field = field.child(crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(
                &clear_key,
                &tr("forge.tasks.search_clear"),
                icons::svg(AppIcon::Close),
            )
            .icon_size(ICON_SM)
            .ink(if clear_hover { fg_text() } else { muted() })
            .fill(if clear_hover {
                fg_u8(ALPHA_SOFT)
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_SM),
            |s: &mut State| s.tasks_query_clear(),
        ));
    }
    if show_hint {
        let modifier = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl" // i18n-ignore
        };
        field = field.child(keycap(modifier)).child(keycap("F"));
    }
    field
}

/// One chip of the Filters popover: 12px medium label with 10px sides and a border.
pub(super) fn filter_chip(
    state: &State,
    key: String,
    label: &str,
    active: bool,
    max_w: f32,
    press: impl Fn(&mut State) + 'static,
) -> (El, f32) {
    let shown = fit_text(label, FS_SMALL, max_w - 20.0, true);
    let w = text_width_px(&shown, FS_SMALL, true).ceil() + 1.0 + 20.0;
    let hovered = is_hovered(state, &key);
    let el = crate::view::widgets::press::Pressable::new(key, label)
        .rest(if active {
            fg_text()
        } else if hovered {
            fg_u8(ALPHA_FAINT)
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .checked(active)
                .size(Size::Fixed(w), Size::Fixed(CONTROL_COMPACT))
                .radius(RADIUS_SM)
                .border(
                    if active {
                        over(divider(), t().surface_raised)
                    } else {
                        composer_border()
                    },
                    1.0,
                )
                .center()
                .child(
                    El::text(
                        shown,
                        FS_SMALL,
                        if active { t().surface } else { fg_text() },
                    )
                    .medium()
                    .size(Size::Fixed(w - 20.0), Size::Fixed(LINE_H_SMALL)),
                ),
            press,
        );
    (el, w)
}

/// Chips laid out in wrapping rows of `width`.
pub(super) fn wrap_filters(chips: Vec<(El, f32)>, width: f32) -> (El, f32) {
    let mut rows: Vec<Vec<El>> = vec![Vec::new()];
    let mut used = 0.0;
    for (chip, w) in chips {
        if used > 0.0 && used + 6.0 + w > width {
            rows.push(Vec::new());
            used = 0.0;
        }
        used += if used > 0.0 { 6.0 + w } else { w };
        if let Some(last) = rows.last_mut() {
            last.push(chip);
        }
    }
    let h = rows.len() as f32 * 24.0 + (rows.len() as f32 - 1.0) * 6.0;
    let mut block = col().size(Size::Fixed(width), Size::Fixed(h)).gap(SPACE_XS);
    for items in rows {
        let mut line = row()
            .size(Size::Fixed(width), Size::Fixed(CONTROL_COMPACT))
            .gap(SPACE_SM)
            .align(Align::Center);
        for item in items {
            line = line.child(item);
        }
        block = block.child(line);
    }
    (block, h)
}

/// The Filters popover under the button: state, draft and the people and labels in the loaded rows.
pub(super) fn filters_popover(state: &State, main_w: f32, height: f32, key_prefix: &str) -> El {
    let width = 320.0_f32.min(main_w - 2.0 * GUTTER);
    let inner = width - 2.0 * 12.0;
    let k = |name: &str| format!("{key_prefix}{name}");
    let body = popover_surface(k("tasks.filters.panel"))
        .role("dialog")
        .label(tr("forge.tasks.filters_aria"))
        .padding(Edges::all(SPACE_LG))
        .gap(SPACE_MD);
    let h = 24.0;

    let (body, h) = state_filters(state, (body, h), inner, key_prefix);
    let (body, h) = people_filters(state, (body, h), inner, key_prefix);
    let panel_h = h.min(height - HEADER_H - TABS_H - 24.0).max(80.0);
    let x = (main_w - GUTTER - width).max(GUTTER);
    let y = HEADER_H + 1.0 + TABS_H - 6.0;
    let scrim = row()
        .key(k("tasks.filters.scrim"))
        .role("button")
        .label(tr("forge.tasks.filters_aria"))
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .on_press(|s: &mut State| s.close_tasks_filters());
    row()
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .layer(1)
        .child(scrim)
        .child(
            body.size(Size::Fixed(width), Size::Fixed(panel_h))
                .clip()
                .absolute(x, y),
        )
}

/// Open, closed, merged and draft chips.
fn state_filters(
    state: &State,
    (mut body, mut h): (El, f32),
    inner: f32,
    key_prefix: &str,
) -> (El, f32) {
    let tasks = state.forge_tasks();
    let query = tasks.parsed_query();
    let kind = tasks.tab_kind();
    let k = |name: &str| format!("{key_prefix}{name}");
    let heading = |text: String| {
        El::text(text, FS_CAPTION, muted())
            .medium()
            .size(Size::Fixed(inner), Size::Fixed(LINE_H_SMALL))
    };
    // State.
    let mut state_chips = Vec::new();
    let mut states = vec![
        (QueryState::Open, "forge.tasks.filter.open", "open"),
        (QueryState::Closed, "forge.tasks.filter.closed", "closed"),
    ];
    if kind == TaskKind::PullRequest {
        states.push((QueryState::Merged, "forge.tasks.filter.merged", "merged"));
    }
    states.push((QueryState::Any, "forge.tasks.filter.any", "any"));
    let current = query.state_or(tasks.state == crate::state::TaskStateFilter::Open);
    for (value, id, slug) in states {
        state_chips.push(filter_chip(
            state,
            k(&format!("tasks.filter.state.{slug}")),
            &tr(id),
            current == value,
            inner,
            move |s: &mut State| s.tasks_filter_state(Some(value)),
        ));
    }
    let (block, bh) = wrap_filters(state_chips, inner);
    body = body
        .child(heading(tr("forge.tasks.filter.state")))
        .child(block);
    h += 14.0 + 8.0 + bh + 8.0;

    // Draft (pull requests).
    if kind == TaskKind::PullRequest {
        let mut chips = Vec::new();
        for (value, id, slug) in [
            (None, "forge.tasks.filter.any", "any"),
            (Some(true), "forge.tasks.filter.drafts", "drafts"),
            (Some(false), "forge.tasks.filter.ready", "ready"),
        ] {
            chips.push(filter_chip(
                state,
                k(&format!("tasks.filter.draft.{slug}")),
                &tr(id),
                query.draft == value,
                inner,
                move |s: &mut State| s.tasks_filter_draft(value),
            ));
        }
        let (block, bh) = wrap_filters(chips, inner);
        body = body
            .child(heading(tr("forge.tasks.filter.draft")))
            .child(block);
        h += 14.0 + 8.0 + bh + 8.0;
    }

    (body, h)
}

/// People and labels taken from the rows already loaded.
fn people_filters(
    state: &State,
    (mut body, mut h): (El, f32),
    inner: f32,
    key_prefix: &str,
) -> (El, f32) {
    let tasks = state.forge_tasks();
    let query = tasks.parsed_query();
    let kind = tasks.tab_kind();
    let k = |name: &str| format!("{key_prefix}{name}");
    let heading = |text: String| {
        El::text(text, FS_CAPTION, muted())
            .medium()
            .size(Size::Fixed(inner), Size::Fixed(LINE_H_SMALL))
    };
    // People and labels from the rows already loaded.
    let pool = tasks.pool();
    let distinct = |values: Vec<String>| {
        let mut out: Vec<String> = Vec::new();
        for value in values {
            if !value.is_empty() && !out.iter().any(|seen| seen.eq_ignore_ascii_case(&value)) {
                out.push(value);
            }
        }
        out.truncate(8);
        out
    };
    let mut sections: Vec<(&str, &str, Vec<String>)> = vec![
        (
            "author",
            "forge.tasks.filter.author",
            distinct(pool.iter().map(|t| t.author.clone()).collect()),
        ),
        (
            "assignee",
            "forge.tasks.filter.assignee",
            distinct(pool.iter().flat_map(|t| t.assignees.clone()).collect()),
        ),
    ];
    if kind == TaskKind::PullRequest {
        sections.push((
            "review-requested",
            "forge.tasks.filter.reviewer",
            distinct(pool.iter().flat_map(|t| t.reviewers.clone()).collect()),
        ));
    }
    sections.push((
        "label",
        "forge.tasks.filter.label",
        distinct(pool.iter().flat_map(|t| t.labels.clone()).collect()),
    ));
    for (qualifier, id, values) in sections {
        body = body.child(heading(tr(id)));
        h += 14.0 + 8.0;
        if values.is_empty() {
            body = body.child(text_line(
                tr("forge.tasks.filter.none"),
                FS_SMALL,
                dim(),
                LINE_H_SMALL,
            ));
            h += 16.0 + 8.0;
            continue;
        }
        let chips = values
            .into_iter()
            .enumerate()
            .map(|(index, value)| {
                let active = query.has(qualifier, &value);
                let label = value.clone();
                filter_chip(
                    state,
                    k(&format!("tasks.filter.{qualifier}.{index}")),
                    &label,
                    active,
                    inner,
                    move |s: &mut State| s.tasks_filter_toggle(qualifier, &value),
                )
            })
            .collect();
        let (block, bh) = wrap_filters(chips, inner);
        body = body.child(block);
        h += bh + 8.0;
    }
    (body, h)
}
