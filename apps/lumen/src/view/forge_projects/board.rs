//! The board grouped by status.

use super::*;
use crate::view::theme::{
    CONTROL_COMPACT, FS_CAPTION, FS_SMALL, ICON_SM, LINE_H_SMALL, RADIUS_MD, RADIUS_SM, RADIUS_XS,
    ROW_DETAIL_H, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS,
};

pub(super) fn board_view(
    state: &State,
    table: &Table,
    main_w: f32,
    height: f32,
    key_prefix: &str,
) -> El {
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
    let col_gap = SPACE_LG;
    let inner = (main_w - GUTTER * 2.0).max(200.0);
    let n = columns.len().max(1) as f32;
    let col_w = ((inner - col_gap * (n - 1.0)) / n).clamp(130.0, 280.0);
    let mut board = row()
        .key(k("projects.board"))
        .role("list")
        .label(format!("{} board", table.title))
        .size(Size::Fixed(main_w), Size::Fixed(height))
        .padding(Edges::xy(GUTTER, SPACE_LG))
        .gap(col_gap)
        .align(Align::Start)
        .clip();
    let mut max_col_h = 120.0_f32;
    for (ci, lane) in columns.iter().enumerate() {
        let (column, col_h) = board_lane(state, table, (ci, lane), (&rows, col_w), key_prefix);
        max_col_h = max_col_h.max(col_h);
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

/// One lane of the board with its cards, and its height.
fn board_lane(
    state: &State,
    table: &Table,
    (ci, (col_key, label, color, _)): (usize, &(String, String, String, String)),
    (rows, col_w): (&[ProjectRow], f32),
    key_prefix: &str,
) -> (El, f32) {
    let k = |name: &str| format!("{key_prefix}{name}");
    let Some(field) = table.view.board_field() else {
        return (col(), 0.0);
    };
    let drag = state
        .kanban_drag()
        .filter(|drag| drag.board == Board::Projects);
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
    // The padding, two lines and the Move button.
    let card_h = 2.0 * SPACE_MD + 2.0 * (LINE_H_SMALL + SPACE_XS) + CONTROL_COMPACT;
    let cards = col_rows.len() as f32;
    let list_h = if col_rows.is_empty() {
        ROW_DETAIL_H
    } else {
        cards * card_h + (cards - 1.0) * SPACE_MD
    };
    let col_h = 3.0 * SPACE_MD + CONTROL_COMPACT + list_h;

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
            mix(t().selected, t().surface, 18.0)
        } else {
            mix(muted(), t().surface, 5.0)
        })
        .border(
            if drop_here {
                t().ring
            } else {
                over(divider(), t().surface)
            },
            1.0,
        )
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_MD, SPACE_MD))
        .gap(SPACE_MD);
    let shown_label = fit_text(label, FS_SMALL, col_w - 46.0, true);
    let count_text = format!("{}", col_rows.len());
    column = column.child(
        row()
            .size(Size::Fixed(col_w - 16.0), Size::Fixed(CONTROL_COMPACT))
            .gap(SPACE_SM)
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
            .child(text_line(count_text, FS_CAPTION, muted(), LINE_H_SMALL)),
    );
    if col_rows.is_empty() {
        column = column.child(
            row()
                .size(Size::Fixed(col_w - 16.0), Size::Fixed(ROW_DETAIL_H))
                .center()
                .child(text_line(
                    tr("forge.projects.no_items"),
                    FS_CAPTION,
                    dim(),
                    LINE_H_SMALL,
                )),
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
    (column, col_h)
}

#[allow(clippy::too_many_arguments, reason = "geometry of one board card")]
pub(super) fn board_card(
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
        fit_text(&combined, FS_CAPTION, width - 16.0, false)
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
            mix(t().selected, t().surface, 18.0)
        } else {
            t().surface
        })
        .border(
            if reorder_target {
                t().ring
            } else {
                over(divider(), t().surface)
            },
            1.0,
        )
        .radius(RADIUS_MD)
        .padding(Edges::all(SPACE_MD))
        .gap(SPACE_XS)
        .child(
            crate::view::widgets::press::Pressable::new(title_key, project_row.title.clone())
                .build(
                    row()
                        .size(Size::Fixed(width - 16.0), Size::Fixed(LINE_H_SMALL))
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
                .size(Size::Fixed(width - 16.0), Size::Fixed(LINE_H_SMALL))
                .align(Align::Center)
                .child(text_line(meta, FS_CAPTION, muted(), LINE_H_SMALL)),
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
                        .size(Size::Fixed(width - 16.0), Size::Fixed(CONTROL_COMPACT))
                        .border(composer_border(), 1.0)
                        .radius(RADIUS_SM)
                        .padding(edges(SPACE_SM, 0.0, SPACE_SM, 0.0))
                        .gap(SPACE_XS)
                        .align(Align::Center)
                        .child(text_line(
                            tr("forge.projects.move"),
                            FS_CAPTION,
                            fg_text(),
                            LINE_H_SMALL,
                        ))
                        .child(spacer())
                        .child(El::icon(ARROW_RIGHT, ICON_SM, muted())),
                    move |s: &mut State| s.projects_begin_edit(&id, &field_id),
                ),
        )
}
