//! The editable project table.

use super::*;

pub(super) fn col_width(field: &ProjectField) -> f32 {
    match field.data_type.as_str() {
        "SINGLE_SELECT" => 148.0,
        "ITERATION" => 150.0,
        "NUMBER" | "DATE" => 112.0,
        "ASSIGNEES" | "LABELS" | "REPOSITORY" => 150.0,
        _ => 150.0,
    }
}

pub(super) fn field_text(row: &ProjectRow, field: &ProjectField) -> String {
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
pub(super) fn group_rows(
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

pub(super) fn table_view(
    state: &State,
    table: &Table,
    main_w: f32,
    height: f32,
    key_prefix: &str,
) -> El {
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

pub(super) fn cell_value(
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
