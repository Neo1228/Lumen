//! GitHub Projects v2 pane: project picker, view tabs, editable table, board by status and a
//! compact roadmap timeline.

use crate::icons::{self, AppIcon};
use crate::state::i18n::Arg;
use crate::state::{Board, ProjectCellEdit, ProjectInputFocus, State};
use crate::theme_tokens::{fg_u8, mix};
use crate::view::brand as rt;
use crate::view::i18n::{tr, tr_args};
use crate::view::page::scrollable_page;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{ALPHA_FAINT, ALPHA_SOFT};
use crate::view::theme::{
    ALPHA_ROW_HOVER, FS_3XS, ICON_MD, ICON_SM, RADIUS_LG, RADIUS_SM, RADIUS_XS,
};
use crate::view::theme::{
    FS_BODY, FS_SMALL, FS_TINY, RADIUS_MD, blue, composer_border, dim, divider, edges, fg_body,
    fg_text, green, muted, over, red, yellow,
};
use crate::view::widgets::chip::{Chip, ChipTone};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::{
    ghost_hover_fill, hairline, is_hovered, loading_pane, popover_surface, spacer,
};
use lumen_integrations::forge::{
    ProjectField, ProjectFieldValue, ProjectRow, ProjectTable as Table, picker_filter_projects,
};

const GUTTER: f32 = 24.0;
const TOOLBAR_H: f32 = 44.0;
const VIEWS_H: f32 = 34.0;
const HEAD_H: f32 = 32.0;
const ROW_H: f32 = 44.0;
const GROUP_H: f32 = 28.0;
const CONTROL_H: f32 = 28.0;
const GAP: f32 = 12.0;
const ACTION_W: f32 = 36.0;

macro_rules! lucide {
    ($body:expr) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
            $body,
            "</svg>"
        )
    };
}

const EXTERNAL_LINK: &str = lucide!(
    r#"<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>"#
);
const CHEVRON_DOWN: &str = lucide!(r#"<path d="m6 9 6 6 6-6"/>"#);
const CIRCLE_DOT: &str =
    lucide!(r#"<circle cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="1"/>"#);
const PULL_REQUEST: &str = lucide!(
    r#"<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M13 6h3a2 2 0 0 1 2 2v7"/><line x1="6" x2="6" y1="9" y2="21"/>"#
);
const ARROW_RIGHT: &str = lucide!(r#"<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>"#);

fn line(text: impl Into<String>, size: f32, color: Color, height: f32) -> El {
    El::text(text, size, color)
        .fit_content()
        .height(Size::Fixed(height))
}

fn label_w(text: &str, size: f32, bold: bool) -> f32 {
    text_width_px(text, size, bold).ceil() + 1.0
}

fn option_color(name: &str) -> Color {
    match name.to_ascii_uppercase().as_str() {
        "BLUE" => blue(),
        "GREEN" => green(),
        "YELLOW" => yellow(),
        "ORANGE" => rt::FORGE_ORANGE,
        "RED" => red(),
        "PINK" => rt::FORGE_PINK,
        "PURPLE" => rt::FORGE_PURPLE,
        _ => muted(),
    }
}

fn option_chip(label: &str, color: Color, width: f32) -> El {
    Chip::new(label)
        .tone(ChipTone::Custom(
            mix(color, t().background, 12.0),
            color,
            mix(color, t().background, 30.0),
        ))
        .width(width)
        .radius(RADIUS_LG)
        .view()
}

/// A 20px initials avatar for project assignees.
fn avatar(login: &str) -> El {
    let palette = [
        rt::FORGE_BLUE,
        rt::FORGE_GREEN,
        rt::FORGE_YELLOW,
        rt::FORGE_PINK,
        rt::FORGE_PURPLE,
        rt::FORGE_ORANGE,
    ];
    let hash = login
        .bytes()
        .fold(7usize, |h, b| h.wrapping_mul(31) ^ usize::from(b));
    let color = palette[hash % palette.len()];
    let initials: String = login
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    row()
        .size(Size::Fixed(20.0), Size::Fixed(20.0))
        .fill(mix(color, t().background, 22.0))
        .border(t().background, 2.0)
        .radius(RADIUS_LG)
        .center()
        .child(
            El::text(initials, FS_3XS, mix(t().foreground, color, 45.0))
                .semibold()
                .fit_content()
                .height(Size::Fixed(14.0)),
        )
}

/// The whole Projects pane: toolbar, view strip, view body and overlays.
pub(super) fn projects_pane(state: &State, main_w: f32, height: f32, key_prefix: &str) -> El {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
    let inner = (main_w - GUTTER * 2.0).max(200.0);

    let mut base = col()
        .key(k("projects.pane"))
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .fill(t().background)
        .clip();

    // ---- toolbar ----
    let mut toolbar = row()
        .size(Size::Fixed(main_w), Size::Fixed(TOOLBAR_H))
        .padding(Edges::xy(GUTTER, 0.0))
        .gap(8.0)
        .align(Align::Center)
        .fill(mix(muted(), t().background, 4.0))
        .border(over(divider(), t().background), 1.0);
    let picker_label = match &projects.active {
        Some(project) => {
            let title = if project.title.is_empty() {
                format!("#{}", project.number)
            } else {
                project.title.clone()
            };
            format!("{} / {title}", project.owner)
        }
        None => tr("forge.projects.choose"),
    };
    let picker_shown = fit_text(&picker_label, FS_SMALL, 220.0, true);
    let picker_w = label_w(&picker_shown, FS_SMALL, true) + 16.0 + 16.0 + 18.0;
    let picker_key = k("projects.picker.btn");
    let picker_hover = is_hovered(state, &picker_key);
    toolbar = toolbar.child(
        crate::view::widgets::press::Pressable::new(picker_key, picker_label.clone())
            .rest(if projects.picker_open || picker_hover {
                fg_u8(ALPHA_ROW_HOVER)
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .checked(projects.picker_open)
                    .size(Size::Fixed(picker_w), Size::Fixed(CONTROL_H))
                    .border(composer_border(), 1.0)
                    .radius(RADIUS_MD)
                    .padding(edges(8.0, 0.0, 6.0, 0.0))
                    .gap(6.0)
                    .align(Align::Center)
                    .child(
                        El::text(picker_shown, FS_SMALL, fg_text())
                            .medium()
                            .fit_content()
                            .height(Size::Fixed(16.0)),
                    )
                    .child(El::icon(CHEVRON_DOWN, ICON_MD, muted())),
                |s: &mut State| s.toggle_projects_picker(),
            ),
    );
    let has_table = projects.table.is_some();
    if has_table || projects.active.is_some() {
        let search_w = (inner * 0.28).clamp(180.0, 320.0).floor();
        let focused = projects.input_focus == ProjectInputFocus::Filter;
        let search_key = k("projects.search");
        let text = if projects.search.is_empty() {
            fit_text(
                &tr("forge.projects.filter_placeholder"),
                FS_SMALL,
                search_w - 44.0,
                false,
            )
        } else {
            let mut tail = projects.search.clone();
            while text_width_px(&tail, FS_SMALL, false) > search_w - 44.0
                && tail.chars().count() > 1
            {
                tail.remove(0);
            }
            tail
        };
        let mut field = row()
            .key(search_key.clone())
            .role("text")
            .label(tr("forge.projects.filter_aria"))
            .focusable(true)
            .size(Size::Fixed(search_w), Size::Fixed(CONTROL_H))
            .border(
                if focused {
                    t().chat_focus_ring
                } else {
                    over(divider(), t().background)
                },
                1.0,
            )
            .fill(mix(fg_text(), t().background, 2.0))
            .radius(RADIUS_MD)
            .padding(edges(8.0, 0.0, 6.0, 0.0))
            .gap(6.0)
            .align(Align::Center)
            .on_press(|s: &mut State| s.projects_focus_filter())
            .child(El::icon(icons::svg(AppIcon::Search), ICON_MD, muted()))
            .child(
                El::text(
                    text,
                    FS_SMALL,
                    if projects.search.is_empty() {
                        dim()
                    } else {
                        fg_text()
                    },
                )
                .fit_content()
                .height(Size::Fixed(16.0)),
            );
        if focused {
            field = field.child(
                row()
                    .size(Size::Fixed(1.5), Size::Fixed(14.0))
                    .fill(fg_text())
                    .blink(),
            );
        }
        field = field.child(spacer());
        if !projects.search.is_empty() {
            let clear_key = k("projects.search.clear");
            let clear_hover = is_hovered(state, &clear_key);
            field = field.child(crate::view::widgets::controls::icon_button(
                state,
                IconButtonSpec::new(
                    &clear_key,
                    &tr("forge.projects.clear_filter"),
                    icons::svg(AppIcon::Close),
                )
                .chip(18.0)
                .icon_size(11.0)
                .ink(if clear_hover { fg_text() } else { muted() })
                .fill(if clear_hover {
                    fg_u8(ALPHA_SOFT)
                } else {
                    Color::TRANSPARENT
                })
                .radius(RADIUS_SM),
                |s: &mut State| s.projects_clear_search(),
            ));
        }
        toolbar = toolbar.child(field);
    }
    toolbar = toolbar.child(spacer());
    if let Some(table) = &projects.table {
        let count = if projects.search.trim().is_empty() {
            table.total_count
        } else {
            projects.visible_rows().len()
        };
        let count_text = tr_args(
            "a11y_i18n.plural.forge.projects.count",
            &[("count", Arg::Usize(count))],
        );
        toolbar = toolbar.child(
            row()
                .key(k("projects.count"))
                .role("status")
                .label(count_text.clone())
                .size(
                    Size::Fixed(label_w(&count_text, FS_TINY, true) + 16.0),
                    Size::Fixed(20.0),
                )
                .fill(mix(muted(), t().background, 8.0))
                .border(over(divider(), t().background), 1.0)
                .radius(RADIUS_LG)
                .center()
                .child(
                    El::text(count_text, FS_TINY, muted())
                        .medium()
                        .fit_content()
                        .height(Size::Fixed(13.0)),
                ),
        );
    }
    let external_enabled = projects
        .table
        .as_ref()
        .is_some_and(|table| !table.url.is_empty());
    let external_key = k("projects.external");
    let external_hover = is_hovered(state, &external_key);
    let refresh_key = k("projects.refresh");
    let refresh_hover = is_hovered(state, &refresh_key);
    toolbar = toolbar
        .child(crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(
                &external_key,
                &tr("forge.projects.open_github"),
                EXTERNAL_LINK,
            )
            .size(CONTROL_H)
            .icon_size(ICON_MD)
            .ink(if external_enabled { fg_text() } else { dim() })
            .fill(if external_hover && external_enabled {
                fg_u8(ALPHA_FAINT)
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_MD)
            .enabled(external_enabled),
            |s: &mut State| s.open_tasks_external(),
        ))
        .child(crate::view::widgets::controls::icon_button(
            state,
            IconButtonSpec::new(
                &refresh_key,
                &tr("forge.projects.refresh"),
                icons::svg(AppIcon::Refresh),
            )
            .size(CONTROL_H)
            .icon_size(ICON_MD)
            .ink(if refresh_hover { fg_text() } else { muted() })
            .fill(if refresh_hover {
                fg_u8(ALPHA_FAINT)
            } else {
                Color::TRANSPARENT
            })
            .radius(RADIUS_MD)
            .busy(projects.table_loading),
            |s: &mut State| s.projects_refresh(),
        ));
    base = base.child(toolbar);

    // ---- view tabs ----
    let mut body_top = TOOLBAR_H;
    if projects.active.is_some() && !projects.views.is_empty() {
        let mut strip = row()
            .size(Size::Fixed(main_w), Size::Fixed(VIEWS_H))
            .padding(Edges::xy(GUTTER, 0.0))
            .gap(6.0)
            .align(Align::Center)
            .border(over(divider(), t().background), 1.0);
        for (index, view) in projects.views.iter().enumerate() {
            let key = k(&format!("projects.view.{index}"));
            let active = projects.active_view.as_deref() == Some(view.id.as_str());
            let hovered = is_hovered(state, &key);
            let shown = fit_text(
                &view.name,
                FS_SMALL,
                (main_w * 0.22).clamp(80.0, 180.0),
                active,
            );
            let w = label_w(&shown, FS_SMALL, active) + 20.0;
            let id = view.id.clone();
            let title = format!("{} · {}", view.name, view.layout_label());
            strip = strip.child(
                crate::view::widgets::press::Pressable::new(key, title)
                    .rest(if active {
                        fg_text()
                    } else if hovered {
                        fg_u8(ALPHA_ROW_HOVER)
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .checked(active)
                            .size(Size::Fixed(w), Size::Fixed(24.0))
                            .radius(RADIUS_SM)
                            .center()
                            .child(
                                El::text(
                                    shown,
                                    FS_SMALL,
                                    if active { t().background } else { fg_text() },
                                )
                                .medium()
                                .fit_content()
                                .height(Size::Fixed(16.0)),
                            ),
                        move |s: &mut State| s.projects_select_view(&id),
                    ),
            );
        }
        base = base.child(strip);
        body_top += VIEWS_H;
    }
    let body_h = (height - body_top).max(60.0);

    // ---- body ----
    let body = if let Some(table) = &projects.table {
        let mut top = 0.0_f32;
        let mut content = col().size(Size::Fixed(main_w), Size::Fixed(body_h)).clip();
        if let Some(error) = &projects.mutation_error {
            let shown = fit_text(error, FS_SMALL, inner, false);
            content = content.child(
                row()
                    .key(k("projects.mutation.error"))
                    .role("status")
                    .size(Size::Fixed(main_w), Size::Fixed(28.0))
                    .padding(Edges::xy(GUTTER, 0.0))
                    .fill(mix(red(), t().background, 10.0))
                    .align(Align::Center)
                    .child(line(shown, FS_SMALL, red(), 16.0)),
            );
            top += 28.0;
        }
        let view_h = (body_h - top).max(40.0);
        let view_el = match table.view.layout.as_str() {
            "BOARD_LAYOUT" => board_view(state, table, main_w, view_h, key_prefix),
            "ROADMAP_LAYOUT" => roadmap_view(state, table, main_w, view_h, key_prefix),
            _ => table_view(state, table, main_w, view_h, key_prefix),
        };
        content.child(
            row()
                .size(Size::Fixed(main_w), Size::Fixed(view_h))
                .child(view_el),
        )
    } else if projects.table_loading {
        col()
            .size(Size::Fixed(main_w), Size::Fixed(body_h))
            .child(loading_pane(&tr("forge.projects.loading"), main_w, 160.0))
    } else if let Some(error) = &projects.table_error {
        col()
            .size(Size::Fixed(main_w), Size::Fixed(body_h))
            .center()
            .gap(8.0)
            .child(line(
                fit_text(error, FS_BODY, inner - 32.0, false),
                FS_BODY,
                red(),
                20.0,
            ))
            .child(
                crate::view::widgets::press::Pressable::new(
                    k("projects.retry"),
                    tr("forge.projects.retry"),
                )
                .build(
                    row()
                        .size(Size::Fixed(84.0), Size::Fixed(CONTROL_H))
                        .border(composer_border(), 1.0)
                        .radius(RADIUS_MD)
                        .center()
                        .child(line(tr("forge.projects.retry"), FS_SMALL, fg_text(), 16.0)),
                    |s: &mut State| s.projects_refresh(),
                ),
            )
    } else if projects.active.is_none() {
        col()
            .key(k("projects.empty"))
            .role("status")
            .label(tr("forge.projects.choose_hint"))
            .size(Size::Fixed(main_w), Size::Fixed(body_h))
            .center()
            .gap(6.0)
            .child(line(
                tr("forge.projects.choose_hint"),
                FS_BODY,
                muted(),
                20.0,
            ))
            .child(line(tr("forge.projects.choose_sub"), FS_SMALL, dim(), 18.0))
    } else {
        col()
            .size(Size::Fixed(main_w), Size::Fixed(body_h))
            .center()
            .child(line(tr("forge.projects.loading"), FS_SMALL, muted(), 18.0))
    };
    base = base.child(body.size(Size::Fixed(main_w), Size::Fixed(body_h)));

    // ---- picker overlay ----
    if projects.picker_open {
        base = base.child(picker_overlay(state, main_w, height, key_prefix));
    }
    // ---- option popup overlay ----
    if let Some(edit) = &projects.edit
        && edit.draft.is_none()
    {
        base = base.child(option_overlay(state, edit, main_w, height, key_prefix));
    }
    base
}

/// The picker popover: search, accessible projects, and add-by-URL/paste.
fn picker_overlay(state: &State, main_w: f32, height: f32, key_prefix: &str) -> El {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
    let width = 360.0_f32.min(main_w - 2.0 * 16.0);
    let inner = width - 16.0;
    let filtered = picker_filter_projects(&projects.list, &projects.picker_query);
    let rows = filtered.iter().take(8).collect::<Vec<_>>();
    let list_h = if projects.loading_list && rows.is_empty() {
        34.0
    } else if projects.list_error.is_some() && rows.is_empty() {
        40.0
    } else if rows.is_empty() {
        34.0
    } else {
        rows.len() as f32 * 44.0
    };
    let paste_error_h = if projects.paste_error.is_some() {
        18.0
    } else {
        0.0
    };
    let panel_h = (44.0 + list_h + 44.0 + paste_error_h + 8.0).min(height - TOOLBAR_H - 8.0);
    let mut panel = popover_surface(k("projects.picker.panel"))
        .role("dialog")
        .label(tr("forge.projects.choose"))
        .padding(Edges::all(0.0))
        .gap(0.0);

    // Search row.
    let searching = projects.input_focus == ProjectInputFocus::PickerSearch;
    let search_text = if projects.picker_query.is_empty() {
        fit_text(
            &tr("forge.projects.picker_search"),
            FS_SMALL,
            inner - 36.0,
            false,
        )
    } else {
        fit_text(&projects.picker_query, FS_SMALL, inner - 36.0, false)
    };
    let mut search = row()
        .key(k("projects.picker.search"))
        .role("text")
        .label(tr("forge.projects.picker_search"))
        .focusable(true)
        .size(Size::Fixed(inner), Size::Fixed(32.0))
        .border(
            if searching {
                t().chat_focus_ring
            } else {
                over(divider(), t().background)
            },
            1.0,
        )
        .fill(mix(fg_text(), t().background, 2.0))
        .radius(RADIUS_MD)
        .padding(edges(8.0, 0.0, 6.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .on_press(|s: &mut State| s.projects_focus_picker_search())
        .child(El::icon(icons::svg(AppIcon::Search), ICON_MD, muted()))
        .child(
            El::text(
                search_text,
                FS_SMALL,
                if projects.picker_query.is_empty() {
                    dim()
                } else {
                    fg_text()
                },
            )
            .fit_content()
            .height(Size::Fixed(16.0)),
        );
    if searching {
        search = search.child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(14.0))
                .fill(fg_text())
                .blink(),
        );
    }
    panel = panel.child(
        row()
            .size(Size::Fixed(width), Size::Fixed(44.0))
            .padding(Edges::xy(8.0, 0.0))
            .align(Align::Center)
            .child(search)
            .child(hairline(over(divider(), t().background), 1.0).absolute(0.0, 43.0)),
    );

    if projects.loading_list && rows.is_empty() {
        panel = panel.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(34.0))
                .padding(Edges::xy(12.0, 0.0))
                .align(Align::Center)
                .child(line(tr("forge.projects.loading"), FS_SMALL, muted(), 16.0)),
        );
    } else if let Some(error) = &projects.list_error
        && rows.is_empty()
    {
        let shown = fit_text(error, FS_SMALL, width - 24.0, false);
        panel = panel.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(40.0))
                .padding(Edges::xy(12.0, 0.0))
                .fill(mix(yellow(), t().background, 10.0))
                .align(Align::Center)
                .child(line(shown, FS_SMALL, yellow(), 16.0)),
        );
    } else if rows.is_empty() {
        panel = panel.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(34.0))
                .padding(Edges::xy(12.0, 0.0))
                .align(Align::Center)
                .child(line(
                    tr("forge.projects.picker_none"),
                    FS_SMALL,
                    dim(),
                    16.0,
                )),
        );
    } else {
        for (index, project) in rows.iter().enumerate() {
            let key = k(&format!("projects.pick.item.{index}"));
            let hovered = is_hovered(state, &key);
            let title_source = if project.title.is_empty() {
                format!("#{}", project.number)
            } else {
                project.title.clone()
            };
            let title = fit_text(&title_source, FS_SMALL, width - 24.0, true);
            let subtitle = fit_text(
                &format!("{} · #{}", project.owner, project.number),
                FS_TINY,
                width - 24.0,
                false,
            );
            panel = panel.child(
                crate::view::widgets::press::Pressable::new(
                    key.clone(),
                    format!("{} {}", project.owner, project.title),
                )
                .rest(if hovered {
                    ghost_hover_fill()
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(width), Size::Fixed(44.0))
                        .padding(Edges::xy(12.0, 0.0))
                        .child(
                            col()
                                .size(Size::Fixed(width - 24.0), Size::Fixed(34.0))
                                .justify(Justify::Center)
                                .gap(1.0)
                                .child(
                                    El::text(title, FS_SMALL, fg_text())
                                        .medium()
                                        .fit_content()
                                        .height(Size::Fixed(16.0)),
                                )
                                .child(
                                    El::text(subtitle, FS_TINY, muted())
                                        .fit_content()
                                        .height(Size::Fixed(13.0)),
                                ),
                        ),
                    move |s: &mut State| s.projects_pick(index),
                ),
            );
        }
    }

    // Paste row.
    let pasting = projects.input_focus == ProjectInputFocus::Paste;
    let paste_text = if projects.paste_input.is_empty() {
        fit_text(
            &tr("forge.projects.paste_placeholder"),
            FS_SMALL,
            inner - 52.0,
            false,
        )
    } else {
        fit_text(&projects.paste_input, FS_SMALL, inner - 52.0, false)
    };
    let mut paste = row()
        .key(k("projects.picker.paste"))
        .role("text")
        .label(tr("forge.projects.paste_placeholder"))
        .focusable(true)
        .size(Size::Fixed(inner - 52.0), Size::Fixed(28.0))
        .border(
            if pasting {
                t().chat_focus_ring
            } else {
                over(divider(), t().background)
            },
            1.0,
        )
        .fill(mix(fg_text(), t().background, 2.0))
        .radius(RADIUS_SM)
        .padding(edges(8.0, 0.0, 6.0, 0.0))
        .align(Align::Center)
        .on_press(|s: &mut State| s.projects_focus_paste())
        .child(
            El::text(
                paste_text,
                FS_SMALL,
                if projects.paste_input.is_empty() {
                    dim()
                } else {
                    fg_text()
                },
            )
            .fit_content()
            .height(Size::Fixed(16.0)),
        );
    if pasting {
        paste = paste.child(
            row()
                .size(Size::Fixed(1.5), Size::Fixed(14.0))
                .fill(fg_text())
                .blink(),
        );
    }
    let add_key = k("projects.picker.add");
    let add_hover = is_hovered(state, &add_key);
    let add_label = tr("forge.projects.add");
    let add_w = label_w(&add_label, FS_SMALL, true) + 20.0;
    let paste_row = row()
        .size(Size::Fixed(width), Size::Fixed(44.0))
        .padding(Edges::xy(8.0, 0.0))
        .gap(6.0)
        .align(Align::Center)
        .border(over(divider(), t().background), 1.0)
        .child(paste)
        .child(
            crate::view::widgets::press::Pressable::new(add_key, add_label.clone())
                .rest(if add_hover {
                    mix(t().primary, t().background, 90.0)
                } else {
                    t().primary
                })
                .build(
                    row()
                        .size(Size::Fixed(add_w), Size::Fixed(28.0))
                        .radius(RADIUS_SM)
                        .center()
                        .child(
                            El::text(add_label, FS_SMALL, t().primary_foreground)
                                .medium()
                                .fit_content()
                                .height(Size::Fixed(16.0)),
                        ),
                    |s: &mut State| s.projects_submit_paste(),
                ),
        );
    panel = panel.child(paste_row);
    if let Some(error) = &projects.paste_error {
        let shown = fit_text(error, FS_TINY, width - 16.0, false);
        panel = panel.child(
            row()
                .key(k("projects.picker.paste_error"))
                .role("status")
                .size(Size::Fixed(width), Size::Fixed(18.0))
                .padding(Edges::xy(8.0, 0.0))
                .child(line(shown, FS_TINY, red(), 14.0)),
        );
    }

    let scrim = row()
        .key(k("projects.picker.scrim"))
        .role("button")
        .label(tr("forge.projects.picker_close"))
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .on_press(|s: &mut State| s.close_projects_picker());
    row()
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .layer(1)
        .child(scrim)
        .child(
            panel
                .size(Size::Fixed(width), Size::Fixed(panel_h))
                .clip()
                .absolute(GUTTER.max(8.0), TOOLBAR_H - 4.0),
        )
}

/// Option / iteration chooser for an open select cell.
fn option_overlay(
    state: &State,
    edit: &ProjectCellEdit,
    main_w: f32,
    height: f32,
    key_prefix: &str,
) -> El {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
    let Some(table) = &projects.table else {
        return row().size(Size::Fixed(1.0), Size::Fixed(1.0));
    };
    let Some(field) = table
        .view
        .fields
        .iter()
        .find(|field| field.id == edit.field_id)
    else {
        return row().size(Size::Fixed(1.0), Size::Fixed(1.0));
    };
    let current = table
        .rows
        .iter()
        .find(|row| row.id == edit.item_id)
        .and_then(|row| row.value(&edit.field_id))
        .cloned();
    let width = 240.0_f32.min(main_w - 32.0);
    let mut panel = popover_surface(k("projects.option.panel"))
        .role("menu")
        .label(field.name.clone())
        .padding(Edges::all(8.0))
        .gap(0.0);
    panel = panel.child(
        row()
            .size(Size::Fixed(width - 16.0), Size::Fixed(24.0))
            .padding(Edges::xy(8.0, 0.0))
            .align(Align::Center)
            .child(
                El::text(
                    fit_text(&field.name, FS_TINY, width - 32.0, true),
                    FS_TINY,
                    muted(),
                )
                .medium()
                .fit_content()
                .height(Size::Fixed(14.0)),
            ),
    );
    let mut rows = 0usize;
    if field.single_select() {
        for (index, option) in field.options.iter().enumerate() {
            let key = k(&format!("projects.option.{index}"));
            let hovered = is_hovered(state, &key);
            let active = current
                .as_ref()
                .and_then(|value| value.single_select())
                .is_some_and(|(id, _)| id == option.id);
            let option_id = option.id.clone();
            let color = option_color(&option.color);
            panel = panel.child(
                crate::view::widgets::press::Pressable::new(key.clone(), option.name.clone())
                    .rest(if hovered {
                        ghost_hover_fill()
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .checked(active)
                            .size(Size::Fixed(width - 16.0), Size::Fixed(28.0))
                            .radius(RADIUS_SM)
                            .padding(Edges::xy(8.0, 0.0))
                            .gap(8.0)
                            .align(Align::Center)
                            .child(
                                row()
                                    .size(Size::Fixed(8.0), Size::Fixed(8.0))
                                    .fill(color)
                                    .radius(RADIUS_XS),
                            )
                            .child(
                                El::text(
                                    fit_text(&option.name, FS_SMALL, width - 84.0, false),
                                    FS_SMALL,
                                    fg_text(),
                                )
                                .fit_content()
                                .height(Size::Fixed(16.0)),
                            )
                            .child(spacer())
                            .child(if active {
                                line("✓", FS_SMALL, fg_text(), 16.0)
                            } else {
                                row().size(Size::Fixed(1.0), Size::Fixed(1.0))
                            }),
                        move |s: &mut State| s.projects_set_option(&option_id),
                    ),
            );
            rows += 1;
        }
    } else if field.iteration_field() {
        for (index, iteration) in field.iterations.iter().enumerate() {
            let key = k(&format!("projects.option.{index}"));
            let hovered = is_hovered(state, &key);
            let active = matches!(
                current.as_ref(),
                Some(ProjectFieldValue::Iteration { iteration_id, .. }) if iteration_id == &iteration.id
            );
            let id = iteration.id.clone();
            panel = panel.child(
                crate::view::widgets::press::Pressable::new(key.clone(), iteration.title.clone())
                    .rest(if hovered {
                        ghost_hover_fill()
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .checked(active)
                            .size(Size::Fixed(width - 16.0), Size::Fixed(28.0))
                            .radius(RADIUS_SM)
                            .padding(Edges::xy(8.0, 0.0))
                            .align(Align::Center)
                            .child(
                                El::text(
                                    fit_text(&iteration.title, FS_SMALL, width - 64.0, false),
                                    FS_SMALL,
                                    fg_text(),
                                )
                                .fit_content()
                                .height(Size::Fixed(16.0)),
                            )
                            .child(spacer())
                            .child(if active {
                                line("✓", FS_SMALL, fg_text(), 16.0)
                            } else {
                                row().size(Size::Fixed(1.0), Size::Fixed(1.0))
                            }),
                        move |s: &mut State| s.projects_set_iteration(&id),
                    ),
            );
            rows += 1;
        }
    }
    let clear_key = k("projects.option.clear");
    let clear_hover = is_hovered(state, &clear_key);
    panel = panel.child(
        crate::view::widgets::press::Pressable::new(
            clear_key.clone(),
            tr("forge.projects.clear_field"),
        )
        .rest(if clear_hover {
            ghost_hover_fill()
        } else {
            Color::TRANSPARENT
        })
        .build(
            row()
                .size(Size::Fixed(width - 16.0), Size::Fixed(28.0))
                .radius(RADIUS_SM)
                .padding(Edges::xy(8.0, 0.0))
                .align(Align::Center)
                .child(line(
                    tr("forge.projects.clear_field"),
                    FS_SMALL,
                    muted(),
                    16.0,
                )),
            |s: &mut State| s.projects_clear_edit_field(),
        ),
    );
    rows += 1;
    let panel_h = 16.0 + 24.0 + rows as f32 * 28.0;
    let scrim = row()
        .key(k("projects.option.scrim"))
        .role("button")
        .label(tr("forge.projects.close_editor"))
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .on_press(|s: &mut State| s.projects_cancel_edit());
    let x = ((main_w - width) * 0.5).max(16.0);
    row()
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .absolute(0.0, 0.0)
        .layer(1)
        .child(scrim)
        .child(
            panel
                .size(Size::Fixed(width), Size::Fixed(panel_h))
                .clip()
                .absolute(x, 96.0),
        )
}

fn col_width(field: &ProjectField) -> f32 {
    match field.data_type.as_str() {
        "SINGLE_SELECT" => 148.0,
        "ITERATION" => 150.0,
        "NUMBER" | "DATE" => 112.0,
        "ASSIGNEES" | "LABELS" | "REPOSITORY" => 150.0,
        _ => 150.0,
    }
}

fn field_text(row: &ProjectRow, field: &ProjectField) -> String {
    if let Some(value) = row.value(&field.id) {
        return value.display();
    }
    match field.data_type.as_str() {
        "TITLE" => row.title.clone(),
        "REPOSITORY" => row.repository.clone(),
        "LABELS" => row.labels.join(", "),
        "ASSIGNEES" => row.assignees.join(", "),
        _ => String::new(),
    }
}

/// Group rows by a field in option / iteration order, extras next, empty last.
fn group_rows(
    rows: &[ProjectRow],
    field: &ProjectField,
) -> Vec<(String, Vec<(usize, ProjectRow)>)> {
    let mut buckets: Vec<(String, Vec<(usize, ProjectRow)>)> = Vec::new();
    let mut labels: Vec<(String, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let key = match row.value(&field.id) {
            Some(ProjectFieldValue::SingleSelect { option_id, .. }) => option_id.clone(),
            Some(ProjectFieldValue::Iteration { iteration_id, .. }) => iteration_id.clone(),
            Some(value) => value.display(),
            None => String::new(),
        };
        if !buckets.iter().any(|(k, _)| k == &key) {
            let label = if key.is_empty() {
                format!("No {}", field.name)
            } else {
                match row.value(&field.id) {
                    Some(ProjectFieldValue::SingleSelect { name, .. }) => name.clone(),
                    Some(ProjectFieldValue::Iteration { title, .. }) => title.clone(),
                    Some(value) => value.display(),
                    None => format!("No {}", field.name),
                }
            };
            labels.push((key.clone(), label));
            buckets.push((key.clone(), Vec::new()));
        }
        if let Some((_, bucket)) = buckets.iter_mut().find(|(k, _)| k == &key) {
            bucket.push((index, row.clone()));
        }
    }
    let mut ordered: Vec<(String, String)> = Vec::new();
    if field.single_select() {
        for option in &field.options {
            if labels.iter().any(|(k, _)| k == &option.id) {
                ordered.push((option.id.clone(), option.name.clone()));
            }
        }
    } else if field.iteration_field() {
        for iteration in &field.iterations {
            if labels.iter().any(|(k, _)| k == &iteration.id) {
                ordered.push((iteration.id.clone(), iteration.title.clone()));
            }
        }
    }
    for (key, label) in &labels {
        if !key.is_empty() && !ordered.iter().any(|(k, _)| k == key) {
            ordered.push((key.clone(), label.clone()));
        }
    }
    if labels.iter().any(|(key, _)| key.is_empty()) {
        ordered.push((String::new(), format!("No {}", field.name)));
    }
    let mut out = Vec::new();
    for (key, label) in ordered {
        if let Some((_, bucket)) = buckets.iter_mut().find(|(k, _)| k == &key) {
            let taken = std::mem::take(bucket);
            if !taken.is_empty() {
                out.push((label, taken));
            }
        }
    }
    out
}

fn table_view(state: &State, table: &Table, main_w: f32, height: f32, key_prefix: &str) -> El {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
    let inner = (main_w - GUTTER * 2.0).max(200.0);
    let rows = projects.visible_rows();
    if table.view.fields.is_empty() {
        return row()
            .size(Size::Fixed(main_w), Size::Fixed(height))
            .center()
            .child(line(
                tr("forge.projects.no_fields"),
                FS_SMALL,
                muted(),
                18.0,
            ));
    }
    // Pick the title field (flexible) and the fixed columns that fit the pane.
    let title_pos = table
        .view
        .fields
        .iter()
        .position(|field| field.data_type == "TITLE")
        .unwrap_or(0);
    let mut chosen: Vec<(usize, &ProjectField, f32)> = Vec::new();
    let title_field = &table.view.fields[title_pos];
    let mut fixed_sum = 0.0;
    let min_title = 180.0;
    chosen.push((title_pos, title_field, 0.0));
    for (index, field) in table.view.fields.iter().enumerate() {
        if index == title_pos {
            continue;
        }
        let width = col_width(field);
        let gaps = GAP * chosen.len() as f32;
        if inner - ACTION_W - fixed_sum - width - min_title - gaps >= 0.0 {
            fixed_sum += width;
            chosen.push((index, field, width));
        }
    }
    chosen.sort_by_key(|(index, _, _)| *index);
    let title_w = (inner - ACTION_W - fixed_sum - GAP * chosen.len() as f32).max(120.0);

    // Header.
    let mut header = row()
        .key(k("projects.table.header"))
        .size(Size::Fixed(main_w), Size::Fixed(HEAD_H))
        .padding(Edges::xy(GUTTER, 0.0))
        .gap(GAP)
        .align(Align::Center)
        .fill(mix(muted(), t().background, 4.0))
        .border(over(divider(), t().background), 1.0);
    for (_, field, width) in &chosen {
        let w = if field.id == title_field.id {
            title_w
        } else {
            *width
        };
        let label = fit_text(&field.name.to_uppercase(), FS_TINY, w, true);
        header = header.child(
            El::text(label, FS_TINY, muted())
                .semibold()
                .fit_content()
                .height(Size::Fixed(14.0)),
        );
    }
    header = header.child(row().size(Size::Fixed(ACTION_W), Size::Fixed(1.0)));

    let group_field = table.view.group_field();
    let mut content = col()
        .key(k("projects.table"))
        .role("table")
        .label(table.title.clone())
        .gap(0.0)
        .child(header);
    let mut content_h = HEAD_H;

    if rows.is_empty() {
        return row()
            .size(Size::Fixed(main_w), Size::Fixed(height))
            .center()
            .child(line(tr("forge.projects.no_rows"), FS_SMALL, muted(), 18.0));
    }

    let render_row = |row_index: usize, project_row: &ProjectRow| -> El {
        let hover_key = k(&format!("projects.row.{row_index}"));
        let hovered = is_hovered(state, &hover_key);
        let mut row_el = row()
            .key(hover_key.clone())
            .role("row")
            .label(project_row.title.clone())
            .size(Size::Fixed(main_w), Size::Fixed(ROW_H))
            .padding(Edges::xy(GUTTER, 0.0))
            .gap(GAP)
            .align(Align::Center)
            .fill(if hovered {
                ghost_hover_fill()
            } else {
                Color::TRANSPARENT
            });
        for (col_idx, (_, field, width)) in chosen.iter().enumerate() {
            let w = if field.id == title_field.id {
                title_w
            } else {
                *width
            };
            let editing = projects
                .edit
                .as_ref()
                .is_some_and(|edit| edit.item_id == project_row.id && edit.field_id == field.id);
            if editing {
                if let Some(edit) = projects.edit.as_ref()
                    && let Some(draft) = &edit.draft
                {
                    let shown = if draft.is_empty() {
                        String::new()
                    } else {
                        fit_text(draft, FS_SMALL, (w - 14.0).max(20.0), false)
                    };
                    let mut input = row()
                        .key(k(&format!("projects.cell.{row_index}.{col_idx}")))
                        .role("text")
                        .label(format!("{} {}", field.name, project_row.title))
                        .focusable(true)
                        .size(Size::Fixed(w), Size::Fixed(28.0))
                        .border(t().chat_focus_ring, 1.0)
                        .fill(mix(fg_text(), t().background, 2.0))
                        .radius(RADIUS_SM)
                        .padding(edges(6.0, 0.0, 6.0, 0.0))
                        .align(Align::Center)
                        .on_press(|s: &mut State| s.projects_focus_cell())
                        .child(
                            El::text(shown, FS_SMALL, fg_text())
                                .fit_content()
                                .height(Size::Fixed(16.0)),
                        );
                    if projects.input_focus == ProjectInputFocus::Cell {
                        input = input.child(
                            row()
                                .size(Size::Fixed(1.5), Size::Fixed(14.0))
                                .fill(fg_text())
                                .blink(),
                        );
                    }
                    row_el = row_el.child(input);
                } else {
                    // Select / iteration cell: its option list is the overlay.
                    row_el = row_el.child(cell_value(
                        state,
                        project_row,
                        row_index,
                        col_idx,
                        field,
                        w,
                        true,
                    ));
                }
                continue;
            }
            row_el = row_el.child(cell_value(
                state,
                project_row,
                row_index,
                col_idx,
                field,
                w,
                false,
            ));
        }
        let ext_key = k(&format!("projects.row.external.{row_index}"));
        let ext_hover = is_hovered(state, &ext_key);
        row_el
            .child(
                row()
                    .size(Size::Fixed(ACTION_W), Size::Fixed(24.0))
                    .align(Align::Center)
                    .justify(Justify::End)
                    .child(crate::view::widgets::controls::icon_button(
                        state,
                        IconButtonSpec::new(
                            &ext_key,
                            &tr("forge.projects.open_item"),
                            EXTERNAL_LINK,
                        )
                        .icon_size(13.0)
                        .ink(if ext_hover { fg_text() } else { muted() })
                        .fill(if ext_hover {
                            fg_u8(ALPHA_SOFT)
                        } else {
                            Color::TRANSPARENT
                        })
                        .radius(RADIUS_SM),
                        move |s: &mut State| s.projects_open_row(row_index),
                    )),
            )
            .child(hairline(over(divider(), t().background), 1.0).absolute(0.0, ROW_H - 1.0))
    };

    if let Some(field) = group_field {
        let groups = group_rows(&rows, field);
        for (gi, (label, bucket)) in groups.into_iter().enumerate() {
            let shown = fit_text(&label, FS_TINY, inner - 48.0, true);
            let count = format!("{}", bucket.len());
            content = content.child(
                row()
                    .key(k(&format!("projects.group.{gi}")))
                    .role("status")
                    .label(label.clone())
                    .size(Size::Fixed(main_w), Size::Fixed(GROUP_H))
                    .padding(Edges::xy(GUTTER, 0.0))
                    .gap(8.0)
                    .align(Align::Center)
                    .fill(mix(muted(), t().background, 7.0))
                    .border(over(divider(), t().background), 1.0)
                    .child(
                        El::text(shown, FS_TINY, fg_body())
                            .semibold()
                            .fit_content()
                            .height(Size::Fixed(14.0)),
                    )
                    .child(line(count, FS_TINY, muted(), 14.0)),
            );
            content_h += GROUP_H;
            for (index, project_row) in &bucket {
                content = content.child(render_row(*index, project_row));
                content_h += ROW_H;
            }
        }
    } else {
        for (index, row) in rows.iter().enumerate() {
            content = content.child(render_row(index, row));
            content_h += ROW_H;
        }
    }

    scrollable_page(
        state,
        Some(crate::state::ScrollRegion::Tasks),
        content.size(Size::Fixed(main_w), Size::Fixed(content_h)),
        state.forge_tasks().scroll_offset(),
        main_w,
        height,
        main_w,
    )
}

fn cell_value(
    _state: &State,
    project_row: &ProjectRow,
    row_index: usize,
    col_idx: usize,
    field: &ProjectField,
    width: f32,
    editing: bool,
) -> El {
    let key = format!("projects.cell.{row_index}.{col_idx}");
    let editable = field.editable();
    let inner_w = (width - 4.0).max(20.0);
    let content = if field.data_type == "TITLE" {
        let glyph = match project_row.item_type.as_str() {
            "PULL_REQUEST" => PULL_REQUEST,
            _ => CIRCLE_DOT,
        };
        let title = fit_text(
            &project_row.title,
            FS_SMALL,
            (inner_w - 18.0).max(20.0),
            true,
        );
        crate::view::widgets::press::Pressable::new(key.clone(), project_row.title.clone())
            .frame(row())
            .size(Size::Fixed(width), Size::Fixed(24.0))
            .gap(5.0)
            .align(Align::Center)
            .on_press(move |s: &mut State| s.projects_open_row(row_index))
            .child(El::icon(
                glyph,
                ICON_SM,
                if project_row.item_type == "PULL_REQUEST" {
                    green()
                } else {
                    muted()
                },
            ))
            .child(
                El::text(title, FS_SMALL, fg_text())
                    .medium()
                    .fit_content()
                    .height(Size::Fixed(16.0)),
            )
    } else if field.data_type == "ASSIGNEES" {
        let people: Vec<String> = match project_row.value(&field.id) {
            Some(ProjectFieldValue::Users(users)) => users.clone(),
            _ => project_row.assignees.clone(),
        };
        if people.is_empty() {
            line("", FS_SMALL, dim(), 16.0)
        } else {
            let mut stack = row()
                .size(Size::Fixed(width), Size::Fixed(22.0))
                .gap(2.0)
                .align(Align::Center);
            for login in people.iter().take(3) {
                stack = stack.child(avatar(login));
            }
            if people.len() > 3 {
                stack = stack.child(line(
                    format!("+{}", people.len() - 3),
                    FS_TINY,
                    muted(),
                    14.0,
                ));
            }
            stack
        }
    } else if field.single_select() || field.iteration_field() {
        let value = project_row.value(&field.id);
        let (label, color) = match value {
            Some(ProjectFieldValue::SingleSelect {
                name,
                color,
                option_id,
            }) => {
                let name_color = if !color.is_empty() {
                    color.as_str()
                } else {
                    field
                        .option(option_id)
                        .map(|option| option.color.as_str())
                        .unwrap_or("")
                };
                (name.clone(), option_color(name_color))
            }
            Some(ProjectFieldValue::Iteration { title, .. }) => (title.clone(), blue()),
            _ => (String::new(), muted()),
        };
        if label.is_empty() {
            line("-", FS_SMALL, dim(), 16.0)
        } else {
            option_chip(&label, color, inner_w)
        }
    } else {
        let text = field_text(project_row, field);
        if text.is_empty() {
            line("-", FS_SMALL, dim(), 16.0)
        } else {
            let shown = fit_text(&text, FS_SMALL, inner_w, false);
            El::text(shown, FS_SMALL, fg_body())
                .fit_content()
                .height(Size::Fixed(16.0))
        }
    };
    if editable && field.data_type != "TITLE" {
        let fill = if editing {
            fg_u8(ALPHA_ROW_HOVER)
        } else {
            Color::TRANSPARENT
        };
        let id = project_row.id.clone();
        let field_id = field.id.clone();
        crate::view::widgets::press::Pressable::new(
            key,
            format!("{} {}", field.name, project_row.title),
        )
        .frame(row())
        .checked(editing)
        .size(Size::Fixed(width), Size::Fixed(28.0))
        .fill(fill)
        .radius(RADIUS_SM)
        .padding(edges(2.0, 0.0, 2.0, 0.0))
        .align(Align::Center)
        .on_press(move |s: &mut State| s.projects_begin_edit(&id, &field_id))
        .child(content)
    } else {
        row()
            .size(Size::Fixed(width), Size::Fixed(28.0))
            .align(Align::Center)
            .child(content)
    }
}

fn board_view(state: &State, table: &Table, main_w: f32, height: f32, key_prefix: &str) -> El {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
    let Some(field) = table.view.board_field() else {
        return table_view(state, table, main_w, height, key_prefix);
    };
    let rows = projects.visible_rows();
    let mut columns: Vec<(String, String, String, String)> = Vec::new(); // key, label, color, kind
    if field.single_select() {
        for option in &field.options {
            columns.push((
                option.id.clone(),
                option.name.clone(),
                option.color.clone(),
                "single".to_owned(),
            ));
        }
    } else if field.iteration_field() {
        for iteration in &field.iterations {
            columns.push((
                iteration.id.clone(),
                iteration.title.clone(),
                String::new(),
                "single".to_owned(),
            ));
        }
    }
    columns.push((
        String::new(),
        format!("No {}", field.name),
        String::new(),
        "single".to_owned(),
    ));
    // Unknown option / iteration ids become extra read-only-ish columns at the end.
    for row in &rows {
        if let Some(value) = row.value(&field.id) {
            let (id, label) = match value {
                ProjectFieldValue::SingleSelect {
                    option_id, name, ..
                } => (option_id.clone(), name.clone()),
                ProjectFieldValue::Iteration {
                    iteration_id,
                    title,
                    ..
                } => (iteration_id.clone(), title.clone()),
                other => (other.display(), other.display()),
            };
            if !columns.iter().any(|(key, _, _, _)| key == &id) {
                columns.push((id, label, String::new(), "single".into()));
            }
        }
    }
    state.kanban_reset(Board::Projects);
    let drag = state
        .kanban_drag()
        .filter(|drag| drag.board == Board::Projects);
    let col_gap = 10.0;
    let inner = (main_w - GUTTER * 2.0).max(200.0);
    let n = columns.len().max(1) as f32;
    let col_w = ((inner - col_gap * (n - 1.0)) / n).clamp(130.0, 280.0);
    let mut board = row()
        .key(k("projects.board"))
        .role("list")
        .label(format!("{} board", table.title))
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .padding(Edges::xy(GUTTER, 12.0))
        .gap(col_gap)
        .align(Align::Start)
        .clip();
    let mut max_col_h = 120.0_f32;
    for (ci, (col_key, label, color, _)) in columns.iter().enumerate() {
        let col_rows: Vec<(usize, &ProjectRow)> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                let value_key = match row.value(&field.id) {
                    Some(ProjectFieldValue::SingleSelect { option_id, .. }) => option_id.clone(),
                    Some(ProjectFieldValue::Iteration { iteration_id, .. }) => iteration_id.clone(),
                    Some(value) => value.display(),
                    None => String::new(),
                };
                &value_key == col_key
            })
            .collect();
        let card_h = 88.0;
        let cards = col_rows.len() as f32;
        let col_h = 42.0 + cards * card_h + (cards.max(1.0) - 1.0) * 8.0 + 10.0;
        max_col_h = max_col_h.max(col_h);
        let dot = option_color(color);
        let lane_key = k(&format!("projects.lane.{ci}"));
        state.kanban_lane(&lane_key, Board::Projects, col_key);
        let drop_here = drag
            .as_ref()
            .is_some_and(|drag| drag.over.as_deref() == Some(col_key.as_str()));
        let mut column = col()
            .key(lane_key)
            .size(Size::Fixed(col_w), Size::Fixed(col_h))
            .fill(if drop_here {
                mix(t().accent, t().background, 18.0)
            } else {
                mix(muted(), t().background, 5.0)
            })
            .border(
                if drop_here {
                    t().ring
                } else {
                    over(divider(), t().background)
                },
                1.0,
            )
            .radius(RADIUS_MD)
            .padding(Edges::xy(8.0, 8.0))
            .gap(8.0);
        let shown_label = fit_text(label, FS_SMALL, col_w - 46.0, true);
        let count_text = format!("{}", col_rows.len());
        column = column.child(
            row()
                .size(Size::Fixed(col_w - 16.0), Size::Fixed(26.0))
                .gap(6.0)
                .align(Align::Center)
                .child(
                    row()
                        .size(Size::Fixed(8.0), Size::Fixed(8.0))
                        .fill(dot)
                        .radius(RADIUS_XS),
                )
                .child(
                    El::text(shown_label, FS_SMALL, fg_text())
                        .medium()
                        .fit_content()
                        .height(Size::Fixed(16.0)),
                )
                .child(spacer())
                .child(line(count_text, FS_TINY, muted(), 14.0)),
        );
        if col_rows.is_empty() {
            column = column.child(
                row()
                    .size(Size::Fixed(col_w - 16.0), Size::Fixed(40.0))
                    .center()
                    .child(line(tr("forge.projects.no_items"), FS_TINY, dim(), 14.0)),
            );
        }
        for (card_index, (row_index, row)) in col_rows.iter().enumerate() {
            let card = board_card(
                state,
                row,
                *row_index,
                col_key,
                field,
                ci,
                card_index,
                col_w - 16.0,
                card_h,
                key_prefix,
            );
            column = column.child(card);
        }
        board = board.child(column);
    }
    let content_h = max_col_h + 24.0;
    scrollable_page(
        state,
        Some(crate::state::ScrollRegion::Tasks),
        col().child(board.size(Size::Fixed(main_w), Size::Fixed(content_h))),
        state.forge_tasks().scroll_offset(),
        main_w,
        height,
        main_w,
    )
}

#[allow(clippy::too_many_arguments, reason = "geometry of one board card")]
fn board_card(
    state: &State,
    project_row: &ProjectRow,
    row_index: usize,
    lane: &str,
    field: &ProjectField,
    col_index: usize,
    card_index: usize,
    width: f32,
    height: f32,
    key_prefix: &str,
) -> El {
    let k = |name: &str| format!("{key_prefix}{name}");
    let title = fit_text(&project_row.title, FS_SMALL, width - 16.0, true);
    let meta = {
        let number = project_row
            .number
            .map(|n| format!("#{n}"))
            .unwrap_or_default();
        let repo = if project_row.repository.is_empty() {
            String::new()
        } else {
            project_row.repository.clone()
        };
        let combined = [number, repo]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        fit_text(&combined, FS_TINY, width - 16.0, false)
    };
    let title_key = k(&format!("projects.card.{col_index}.{card_index}"));
    state.kanban_card(&title_key, Board::Projects, lane, &project_row.id);
    let carried = state
        .kanban_drag()
        .is_some_and(|drag| drag.board == Board::Projects && drag.card == project_row.id);
    let reorder_target = state.kanban_drag().is_some_and(|drag| {
        drag.board == Board::Projects && drag.over_card.as_deref() == Some(project_row.id.as_str())
    });
    let hovered = is_hovered(state, &title_key);
    let move_key = k(&format!("projects.card.move.{row_index}"));
    let move_hover = is_hovered(state, &move_key);
    let id = project_row.id.clone();
    let field_id = field.id.clone();
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(if carried {
            fg_u8(ALPHA_ROW_HOVER)
        } else if reorder_target || hovered {
            mix(t().accent, t().background, 18.0)
        } else {
            t().background
        })
        .border(
            if reorder_target {
                t().ring
            } else {
                over(divider(), t().background)
            },
            1.0,
        )
        .radius(RADIUS_MD)
        .padding(Edges::all(8.0))
        .gap(4.0)
        .child(
            crate::view::widgets::press::Pressable::new(title_key, project_row.title.clone())
                .build(
                    row()
                        .size(Size::Fixed(width - 16.0), Size::Fixed(18.0))
                        .align(Align::Center)
                        .child(
                            El::text(title, FS_SMALL, fg_text())
                                .medium()
                                .fit_content()
                                .height(Size::Fixed(16.0)),
                        ),
                    move |s: &mut State| s.projects_open_row(row_index),
                ),
        )
        .child(
            row()
                .size(Size::Fixed(width - 16.0), Size::Fixed(16.0))
                .align(Align::Center)
                .child(line(meta, FS_TINY, muted(), 14.0)),
        )
        .child(
            crate::view::widgets::press::Pressable::new(move_key, tr("forge.projects.move"))
                .rest(if move_hover {
                    fg_u8(ALPHA_FAINT)
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(width - 16.0), Size::Fixed(24.0))
                        .border(composer_border(), 1.0)
                        .radius(RADIUS_SM)
                        .padding(edges(6.0, 0.0, 6.0, 0.0))
                        .gap(4.0)
                        .align(Align::Center)
                        .child(line(tr("forge.projects.move"), FS_TINY, fg_text(), 14.0))
                        .child(spacer())
                        .child(El::icon(ARROW_RIGHT, ICON_SM, muted())),
                    move |s: &mut State| s.projects_begin_edit(&id, &field_id),
                ),
        )
}

/// Days since the epoch for a `YYYY-MM-DD` date.
fn date_day(text: &str) -> Option<i64> {
    let mut parts = text.trim().split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

fn day_label(day: i64) -> String {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Start/end day of a row from the view's date/iteration fields.
fn row_span(table: &Table, row: &ProjectRow) -> Option<(i64, i64)> {
    let date_fields: Vec<&ProjectField> = table
        .view
        .fields
        .iter()
        .filter(|field| field.data_type == "DATE")
        .collect();
    if !date_fields.is_empty() {
        let find = |needle: &str| -> Option<&ProjectField> {
            date_fields
                .iter()
                .copied()
                .find(|field| field.name.to_ascii_lowercase().contains(needle))
        };
        let start_field = find("start")
            .or_else(|| find("begin"))
            .or_else(|| date_fields.first().copied());
        let end_field = find("end")
            .or_else(|| find("due"))
            .or_else(|| find("target"))
            .or_else(|| {
                if date_fields.len() > 1 {
                    date_fields.get(1).copied()
                } else {
                    None
                }
            });
        let start_day = start_field.and_then(|field| match row.value(&field.id) {
            Some(ProjectFieldValue::Date(date)) => date_day(date),
            _ => None,
        });
        let end_day = end_field.and_then(|field| match row.value(&field.id) {
            Some(ProjectFieldValue::Date(date)) => date_day(date),
            _ => None,
        });
        match (start_day, end_day) {
            (Some(start), Some(end)) => {
                return Some((start, end.max(start + 1)));
            }
            (Some(start), None) => return Some((start, start + 1)),
            (None, Some(end)) => return Some((end - 1, end)),
            (None, None) => {}
        }
    }
    for field in &table.view.fields {
        if field.iteration_field()
            && let Some(ProjectFieldValue::Iteration {
                start_date,
                duration,
                ..
            }) = row.value(&field.id)
            && let Some(start) = date_day(start_date)
        {
            let duration = i64::from((*duration).max(1));
            return Some((start, start + duration));
        }
    }
    None
}

fn roadmap_view(state: &State, table: &Table, main_w: f32, height: f32, key_prefix: &str) -> El {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
    let rows = projects.visible_rows();
    let inner = (main_w - GUTTER * 2.0).max(200.0);
    let spans: Vec<(usize, Option<(i64, i64)>)> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| (index, row_span(table, row)))
        .collect();
    let known: Vec<(i64, i64)> = spans.iter().filter_map(|(_, span)| *span).collect();
    if known.is_empty() {
        return row()
            .size(Size::Fixed(main_w), Size::Fixed(height))
            .center()
            .child(line(
                tr("forge.projects.roadmap_no_dates"),
                FS_SMALL,
                muted(),
                18.0,
            ));
    }
    let min_day = known.iter().map(|(start, _)| *start).min().unwrap_or(0);
    let max_day = known
        .iter()
        .map(|(_, end)| *end)
        .max()
        .unwrap_or(min_day)
        .max(min_day + 7);
    let span_days = (max_day - min_day).max(1) as f32;
    let label_w = (inner * 0.3).clamp(140.0, 240.0);
    let track_w = (inner - label_w - 16.0).max(80.0);
    let mut content = col().size(Size::Fixed(main_w), Size::Fixed(0.0)).gap(0.0);
    let mut content_h = 0.0;
    // Timeline header.
    let mid = min_day + (max_day - min_day) / 2;
    let mut axis = row()
        .key(k("projects.roadmap.axis"))
        .size(Size::Fixed(main_w), Size::Fixed(30.0))
        .padding(Edges::xy(GUTTER, 0.0))
        .gap(16.0)
        .align(Align::Center);
    axis = axis
        .child(row().size(Size::Fixed(label_w), Size::Fixed(20.0)))
        .child(
            row()
                .size(Size::Fixed(track_w), Size::Fixed(20.0))
                .gap(0.0)
                .align(Align::Center)
                .child(line(day_label(min_day), FS_TINY, muted(), 14.0))
                .child(spacer())
                .child(line(day_label(mid), FS_TINY, muted(), 14.0))
                .child(spacer())
                .child(line(day_label(max_day), FS_TINY, muted(), 14.0)),
        );
    content = content.child(axis);
    content_h += 30.0;
    for (row_index, span) in &spans {
        let item = &rows[*row_index];
        let key = k(&format!("projects.roadmap.row.{row_index}"));
        let hovered = is_hovered(state, &key);
        let title_w = (label_w - 12.0).max(40.0);
        let title = fit_text(&item.title, FS_SMALL, title_w, true);
        let mut bar = row()
            .size(Size::Fixed(track_w), Size::Fixed(12.0))
            .fill(mix(muted(), t().background, 10.0))
            .radius(RADIUS_SM);
        if let Some((start, end)) = span {
            let x = ((*start - min_day) as f32 / span_days * track_w).clamp(0.0, track_w);
            let w = ((*end - *start) as f32 / span_days * track_w).max(6.0);
            let w = w.min((track_w - x).max(6.0));
            let color = if *end < min_day + 3 { green() } else { blue() };
            bar = bar.child(
                row()
                    .size(Size::Fixed(w), Size::Fixed(12.0))
                    .fill(mix(color, t().background, 60.0))
                    .radius(RADIUS_SM)
                    .absolute(x, 0.0),
            );
        }
        let row_el = crate::view::widgets::press::Pressable::new(key, item.title.clone())
            .rest(if hovered {
                ghost_hover_fill()
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(main_w), Size::Fixed(32.0))
                    .padding(Edges::xy(GUTTER, 0.0))
                    .gap(16.0)
                    .align(Align::Center)
                    .child(
                        El::text(title, FS_SMALL, fg_text())
                            .medium()
                            .fit_content()
                            .height(Size::Fixed(16.0)),
                    )
                    .child(bar),
                {
                    let row_index = *row_index;
                    move |s: &mut State| s.projects_open_row(row_index)
                },
            );
        content = content.child(row_el);
        content_h += 32.0;
    }
    let _ = table;
    scrollable_page(
        state,
        Some(crate::state::ScrollRegion::Tasks),
        content.size(Size::Fixed(main_w), Size::Fixed(content_h)),
        state.forge_tasks().scroll_offset(),
        main_w,
        height,
        main_w,
    )
}
