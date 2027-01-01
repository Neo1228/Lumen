//! GitHub Projects v2 pane: project picker, view tabs, editable table, board by status and a
//! compact roadmap timeline.

use crate::icons::{self, AppIcon};
use crate::state::{Board, ProjectCellEdit, ProjectInputFocus, State};
use crate::theme_tokens::{fg_u8, mix};
use crate::view::brand as rt;
use crate::view::i18n::{tr, tr_args};
use crate::view::page::scrollable_page;
use crate::view::prelude::*;
use crate::view::text::{fit_text, monogram, text_width_px};
use crate::view::theme::{ALPHA_FAINT, ALPHA_SOFT, SPACE_MD, SPACE_SM};
use crate::view::theme::{ALPHA_ROW_HOVER, FS_CAPTION, ICON_MD, ICON_SM, RADIUS_MD, RADIUS_SM, RADIUS_XS};
use crate::view::theme::{FS_BODY, FS_SMALL, blue, composer_border, dim, divider, edges, fg_body, fg_text, green, muted, over, red, yellow};
use crate::view::widgets::chip::{Chip, ChipTone};
use crate::view::widgets::controls::IconButtonSpec;
use crate::view::widgets::surfaces::Banner;
use crate::view::widgets::text_line;
use crate::view::widgets::{
    ghost_hover_fill, hairline, is_hovered, loading_pane, popover_surface, spacer,
};
use lumen_i18n::Arg;
use lumen_integrations::forge::{
    ProjectField, ProjectFieldValue, ProjectRow, ProjectTable as Table, picker_filter_projects,
};

const GUTTER: f32 = SPACE_3XL;
const TOOLBAR_H: f32 = ROW_DETAIL_H;
const VIEWS_H: f32 = CONTROL_LARGE;
const HEAD_H: f32 = CONTROL_LARGE;
const ROW_H: f32 = ROW_DETAIL_H;
const GROUP_H: f32 = CONTROL;
const CONTROL_H: f32 = CONTROL;
const GAP: f32 = SPACE_LG;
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

mod board;
mod pickers;
mod roadmap;
mod table;

use board::board_view;
use pickers::{option_overlay, picker_overlay};
use roadmap::roadmap_view;
use table::table_view;
use crate::view::theme::{SPACE_3XL, SPACE_LG};
use crate::view::theme::{CONTROL, CONTROL_COMPACT, CONTROL_INNER, CONTROL_LARGE, ROW_DETAIL_H, SPACE_XS};
use crate::view::theme::LINE_H_SMALL;
use crate::view::theme::LINE_H_BODY;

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
        .tone(ChipTone::Tint(color))
        .width(width)
        .radius(RADIUS_MD)
        .view()
}

/// A 20px letter avatar for project assignees.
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
    let initials = monogram(login);
    row()
        .size(Size::Fixed(CONTROL_INNER), Size::Fixed(CONTROL_INNER))
        .fill(mix(color, t().surface, 22.0))
        .border(t().surface, 2.0)
        .radius(RADIUS_MD)
        .center()
        .child(
            El::text(initials, FS_CAPTION, mix(t().text, color, 45.0))
                .semibold()
                .fit_content()
                .height(Size::Fixed(LINE_H_SMALL)),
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
        .fill(t().surface)
        .clip();

    // ---- toolbar ----
    let mut toolbar = row()
        .size(Size::Fixed(main_w), Size::Fixed(TOOLBAR_H))
        .padding(Edges::xy(GUTTER, 0.0))
        .gap(SPACE_MD)
        .align(Align::Center)
        .fill(mix(muted(), t().surface, 4.0))
        .border(over(divider(), t().surface), 1.0);
    toolbar = toolbar.child(project_picker(state, key_prefix));
    if projects.table.is_some() || projects.active.is_some() {
        toolbar = toolbar.child(filter_field(state, inner, key_prefix));
    }
    toolbar = toolbar.child(spacer());
    toolbar = toolbar.children(row_count(state, key_prefix));
    base = base.child(toolbar_actions(state, toolbar, key_prefix));
    // ---- view tabs ----
    let mut body_top = TOOLBAR_H;
    if projects.active.is_some() && !projects.views.is_empty() {
        base = base.child(view_tabs(state, main_w, key_prefix));
        body_top += VIEWS_H;
    }
    let body_h = (height - body_top).max(60.0);

    // ---- body ----
    let body = projects_body(state, (main_w, body_h), key_prefix);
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

/// The button naming the open project.
fn project_picker(state: &State, key_prefix: &str) -> El {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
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

    crate::view::widgets::press::Pressable::new(picker_key, picker_label)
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
                .padding(edges(SPACE_MD, 0.0, SPACE_SM, 0.0))
                .gap(SPACE_SM)
                .align(Align::Center)
                .child(
                    El::text(picker_shown, FS_SMALL, fg_text())
                        .medium()
                        .fit_content()
                        .height(Size::Fixed(16.0)),
                )
                .child(El::icon(CHEVRON_DOWN, ICON_MD, muted())),
            |s: &mut State| s.toggle_projects_picker(),
        )
}

fn filter_field(state: &State, inner: f32, key_prefix: &str) -> El {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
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
        while text_width_px(&tail, FS_SMALL, false) > search_w - 44.0 && tail.chars().count() > 1 {
            tail.remove(0);
        }
        tail
    };
    let mut field = row()
        .key(search_key)
        .role("text")
        .label(tr("forge.projects.filter_aria"))
        .focusable(true)
        .size(Size::Fixed(search_w), Size::Fixed(CONTROL_H))
        .border(
            if focused {
                t().ring
            } else {
                over(divider(), t().surface)
            },
            1.0,
        )
        .fill(mix(fg_text(), t().surface, 2.0))
        .radius(RADIUS_MD)
        .padding(edges(SPACE_MD, 0.0, SPACE_SM, 0.0))
        .gap(SPACE_SM)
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
            .icon_size(ICON_SM)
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
    field
}

/// How many rows the table holds, or how many match the filter.
fn row_count(state: &State, key_prefix: &str) -> Option<El> {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
    let table = projects.table.as_ref()?;
    let count = if projects.search.trim().is_empty() {
        table.total_count
    } else {
        projects.visible_rows().len()
    };
    let count_text = tr_args(
        "a11y_i18n.plural.forge.projects.count",
        &[("count", Arg::Usize(count))],
    );
    Some(
        row()
            .key(k("projects.count"))
            .role("status")
            .label(count_text.clone())
            .size(
                Size::Fixed(label_w(&count_text, FS_CAPTION, true) + 16.0),
                Size::Fixed(20.0),
            )
            .fill(mix(muted(), t().surface, 8.0))
            .border(over(divider(), t().surface), 1.0)
            .radius(RADIUS_MD)
            .center()
            .child(
                El::text(count_text, FS_CAPTION, muted())
                    .medium()
                    .fit_content()
                    .height(Size::Fixed(LINE_H_SMALL)),
            ),
    )
}

/// Open on the web, and refresh.
fn toolbar_actions(state: &State, toolbar: El, key_prefix: &str) -> El {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
    let external_enabled = projects
        .table
        .as_ref()
        .is_some_and(|table| !table.url.is_empty());
    let external_key = k("projects.external");
    let external_hover = is_hovered(state, &external_key);
    let refresh_key = k("projects.refresh");
    let refresh_hover = is_hovered(state, &refresh_key);
    toolbar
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
        ))
}

/// One chip per saved view.
fn view_tabs(state: &State, main_w: f32, key_prefix: &str) -> El {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
    let mut strip = row()
        .size(Size::Fixed(main_w), Size::Fixed(VIEWS_H))
        .padding(Edges::xy(GUTTER, 0.0))
        .gap(SPACE_SM)
        .align(Align::Center)
        .border(over(divider(), t().surface), 1.0);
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
                        .size(Size::Fixed(w), Size::Fixed(CONTROL_COMPACT))
                        .radius(RADIUS_SM)
                        .center()
                        .child(
                            El::text(
                                shown,
                                FS_SMALL,
                                if active { t().surface } else { fg_text() },
                            )
                            .medium()
                            .fit_content()
                            .height(Size::Fixed(16.0)),
                        ),
                    move |s: &mut State| s.projects_select_view(&id),
                ),
        );
    }
    strip
}

/// The view of the table, or what is being waited for.
fn projects_body(state: &State, (main_w, body_h): (f32, f32), key_prefix: &str) -> El {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
    let inner = (main_w - GUTTER * 2.0).max(200.0);
    if let Some(table) = &projects.table {
        let mut top = 0.0_f32;
        let mut content = col().size(Size::Fixed(main_w), Size::Fixed(body_h)).clip();
        if let Some(error) = &projects.mutation_error {
            let key = k("projects.mutation.error");
            content = content.child(
                row()
                    .size(Size::Fixed(main_w), Size::Fixed(CONTROL_LARGE))
                    .padding(Edges::xy(GUTTER, 0.0))
                    .child(Banner::new(&key, error, inner).build()),
            );
            top += 32.0;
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
        let retry_key = k("projects.retry");
        let (banner, _) = Banner::unkeyed(error, inner - 32.0)
            .action(&retry_key, &tr("forge.projects.retry"), |s: &mut State| {
                s.projects_refresh();
            })
            .wrapped(state);
        col()
            .size(Size::Fixed(main_w), Size::Fixed(body_h))
            .center()
            .child(banner)
    } else if projects.active.is_none() {
        col()
            .key(k("projects.empty"))
            .role("status")
            .label(tr("forge.projects.choose_hint"))
            .size(Size::Fixed(main_w), Size::Fixed(body_h))
            .center()
            .gap(SPACE_XS)
            .child(text_line(
                tr("forge.projects.choose_hint"),
                FS_BODY,
                muted(),
                LINE_H_BODY,
            ))
            .child(text_line(
                tr("forge.projects.choose_sub"),
                FS_SMALL,
                dim(),
                LINE_H_BODY,
            ))
    } else {
        col()
            .size(Size::Fixed(main_w), Size::Fixed(body_h))
            .center()
            .child(text_line(
                tr("forge.projects.loading"),
                FS_SMALL,
                muted(),
                LINE_H_BODY,
            ))
    }
}
