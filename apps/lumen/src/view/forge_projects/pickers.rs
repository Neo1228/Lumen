//! The project picker and option overlays.

use super::*;
use crate::view::theme::{
    CONTROL, CONTROL_COMPACT, CONTROL_LARGE, FS_CAPTION, FS_SMALL, ICON_MD, LINE_H_SMALL,
    RADIUS_MD, RADIUS_SM, RADIUS_XS, ROW_DETAIL_H, SPACE_LG, SPACE_MD, SPACE_SM,
};

/// The picker popover: search, accessible projects, and add-by-URL/paste.
pub(super) fn picker_overlay(state: &State, main_w: f32, height: f32, key_prefix: &str) -> El {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
    let width = 360.0_f32.min(main_w - 2.0 * 16.0);
    let filtered = picker_filter_projects(&projects.list, &projects.picker_query);
    let rows = filtered.iter().take(8).collect::<Vec<_>>();
    let list_h = if projects.loading_list && rows.is_empty() {
        CONTROL_LARGE
    } else if projects.list_error.is_some() && rows.is_empty() {
        ROW_DETAIL_H
    } else if rows.is_empty() {
        CONTROL_LARGE
    } else {
        rows.len() as f32 * ROW_DETAIL_H
    };
    let paste_error_h = if projects.paste_error.is_some() {
        LINE_H_SMALL
    } else {
        0.0
    };
    let panel_h = (44.0 + list_h + 44.0 + paste_error_h + 8.0).min(height - TOOLBAR_H - 8.0);
    let mut panel = popover_surface(k("projects.picker.panel"))
        .role("dialog")
        .label(tr("forge.projects.choose"))
        .padding(Edges::all(0.0))
        .gap(0.0);

    panel = panel.child(picker_search(state, width, key_prefix));
    panel = picker_results(state, panel, width, key_prefix);
    panel = picker_paste(state, panel, width, key_prefix);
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

fn picker_search(state: &State, width: f32, key_prefix: &str) -> El {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
    let inner = width - 16.0;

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
        .size(Size::Fixed(inner), Size::Fixed(CONTROL_LARGE))
        .border(
            if searching {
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

    row()
        .size(Size::Fixed(width), Size::Fixed(ROW_DETAIL_H))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .align(Align::Center)
        .child(search)
        .child(hairline(over(divider(), t().surface), 1.0).absolute(0.0, ROW_DETAIL_H - 1.0))
}

/// The projects that match, or why there are none.
fn picker_results(state: &State, mut panel: El, width: f32, key_prefix: &str) -> El {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
    let filtered = picker_filter_projects(&projects.list, &projects.picker_query);
    let rows = filtered.iter().take(8).collect::<Vec<_>>();

    if projects.loading_list && rows.is_empty() {
        panel = panel.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(CONTROL_LARGE))
                .padding(Edges::xy(SPACE_LG, 0.0))
                .align(Align::Center)
                .child(text_line(
                    tr("forge.projects.loading"),
                    FS_SMALL,
                    muted(),
                    LINE_H_SMALL,
                )),
        );
    } else if let Some(error) = &projects.list_error
        && rows.is_empty()
    {
        let shown = fit_text(error, FS_SMALL, width - 24.0, false);
        panel = panel.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(ROW_DETAIL_H))
                .padding(Edges::xy(SPACE_LG, 0.0))
                .fill(mix(yellow(), t().surface, 10.0))
                .align(Align::Center)
                .child(text_line(shown, FS_SMALL, yellow(), LINE_H_SMALL)),
        );
    } else if rows.is_empty() {
        panel = panel.child(
            row()
                .size(Size::Fixed(width), Size::Fixed(CONTROL_LARGE))
                .padding(Edges::xy(SPACE_LG, 0.0))
                .align(Align::Center)
                .child(text_line(
                    tr("forge.projects.picker_none"),
                    FS_SMALL,
                    dim(),
                    LINE_H_SMALL,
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
                FS_CAPTION,
                width - 24.0,
                false,
            );
            panel = panel.child(
                crate::view::widgets::press::Pressable::new(
                    key,
                    format!("{} {}", project.owner, project.title),
                )
                .rest(if hovered {
                    ghost_hover_fill()
                } else {
                    Color::TRANSPARENT
                })
                .build(
                    row()
                        .size(Size::Fixed(width), Size::Fixed(ROW_DETAIL_H))
                        .padding(Edges::xy(SPACE_LG, 0.0))
                        .child(
                            col()
                                .size(Size::Fixed(width - 24.0), Size::Fixed(2.0 * LINE_H_SMALL))
                                .justify(Justify::Center)
                                .gap(0.0)
                                .child(
                                    El::text(title, FS_SMALL, fg_text())
                                        .medium()
                                        .fit_content()
                                        .height(Size::Fixed(16.0)),
                                )
                                .child(
                                    El::text(subtitle, FS_CAPTION, muted())
                                        .fit_content()
                                        .height(Size::Fixed(LINE_H_SMALL)),
                                ),
                        ),
                    move |s: &mut State| s.projects_pick(index),
                ),
            );
        }
    }

    panel
}

/// The field for a pasted project link, and what was wrong with it.
fn picker_paste(state: &State, mut panel: El, width: f32, key_prefix: &str) -> El {
    let projects = &state.forge_tasks().projects;
    let k = |name: &str| format!("{key_prefix}{name}");
    let inner = width - 16.0;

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
        .size(Size::Fixed(inner - 52.0), Size::Fixed(CONTROL))
        .border(
            if pasting {
                t().ring
            } else {
                over(divider(), t().surface)
            },
            1.0,
        )
        .fill(mix(fg_text(), t().surface, 2.0))
        .radius(RADIUS_SM)
        .padding(edges(SPACE_MD, 0.0, SPACE_SM, 0.0))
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
        .size(Size::Fixed(width), Size::Fixed(ROW_DETAIL_H))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_SM)
        .align(Align::Center)
        .border(over(divider(), t().surface), 1.0)
        .child(paste)
        .child(
            crate::view::widgets::press::Pressable::new(add_key, add_label.clone())
                .rest(if add_hover {
                    mix(t().accent, t().surface, 90.0)
                } else {
                    t().accent
                })
                .build(
                    row()
                        .size(Size::Fixed(add_w), Size::Fixed(CONTROL))
                        .radius(RADIUS_SM)
                        .center()
                        .child(
                            El::text(add_label, FS_SMALL, t().on_accent)
                                .medium()
                                .fit_content()
                                .height(Size::Fixed(16.0)),
                        ),
                    |s: &mut State| s.projects_submit_paste(),
                ),
        );
    panel = panel.child(paste_row);
    if let Some(error) = &projects.paste_error {
        let shown = fit_text(error, FS_CAPTION, width - 16.0, false);
        panel = panel.child(
            row()
                .key(k("projects.picker.paste_error"))
                .role("status")
                .size(Size::Fixed(width), Size::Fixed(LINE_H_SMALL))
                .padding(Edges::xy(SPACE_MD, 0.0))
                .child(text_line(shown, FS_CAPTION, red(), LINE_H_SMALL)),
        );
    }

    panel
}

/// Option / iteration chooser for an open select cell.
pub(super) fn option_overlay(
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
        .padding(Edges::all(SPACE_MD))
        .gap(0.0);
    panel = panel.child(
        row()
            .size(Size::Fixed(width - 16.0), Size::Fixed(CONTROL_COMPACT))
            .padding(Edges::xy(SPACE_MD, 0.0))
            .align(Align::Center)
            .child(
                El::text(
                    fit_text(&field.name, FS_CAPTION, width - 32.0, true),
                    FS_CAPTION,
                    muted(),
                )
                .medium()
                .fit_content()
                .height(Size::Fixed(LINE_H_SMALL)),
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
                crate::view::widgets::press::Pressable::new(key, option.name.clone())
                    .rest(if hovered {
                        ghost_hover_fill()
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .checked(active)
                            .size(Size::Fixed(width - 16.0), Size::Fixed(CONTROL))
                            .radius(RADIUS_SM)
                            .padding(Edges::xy(SPACE_MD, 0.0))
                            .gap(SPACE_MD)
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
                                text_line("✓", FS_SMALL, fg_text(), LINE_H_SMALL)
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
                crate::view::widgets::press::Pressable::new(key, iteration.title.clone())
                    .rest(if hovered {
                        ghost_hover_fill()
                    } else {
                        Color::TRANSPARENT
                    })
                    .build(
                        row()
                            .checked(active)
                            .size(Size::Fixed(width - 16.0), Size::Fixed(CONTROL))
                            .radius(RADIUS_SM)
                            .padding(Edges::xy(SPACE_MD, 0.0))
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
                                text_line("✓", FS_SMALL, fg_text(), LINE_H_SMALL)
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
        crate::view::widgets::press::Pressable::new(clear_key, tr("forge.projects.clear_field"))
            .rest(if clear_hover {
                ghost_hover_fill()
            } else {
                Color::TRANSPARENT
            })
            .build(
                row()
                    .size(Size::Fixed(width - 16.0), Size::Fixed(CONTROL))
                    .radius(RADIUS_SM)
                    .padding(Edges::xy(SPACE_MD, 0.0))
                    .align(Align::Center)
                    .child(text_line(
                        tr("forge.projects.clear_field"),
                        FS_SMALL,
                        muted(),
                        LINE_H_SMALL,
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
