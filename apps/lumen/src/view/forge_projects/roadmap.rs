//! The compact roadmap timeline.

use super::*;
use crate::view::theme::{
    CONTROL, CONTROL_INNER, CONTROL_LARGE, FS_CAPTION, FS_SMALL, LINE_H_BODY, LINE_H_SMALL,
    RADIUS_SM, SPACE_XL,
};

/// Days since the epoch for a `YYYY-MM-DD` date.
pub(super) fn date_day(text: &str) -> Option<i64> {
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

pub(super) fn day_label(day: i64) -> String {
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
pub(super) fn row_span(table: &Table, row: &ProjectRow) -> Option<(i64, i64)> {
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

pub(super) fn roadmap_view(
    state: &State,
    table: &Table,
    main_w: f32,
    height: f32,
    key_prefix: &str,
) -> El {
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
            .child(text_line(
                tr("forge.projects.roadmap_no_dates"),
                FS_SMALL,
                muted(),
                LINE_H_BODY,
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
        .size(Size::Fixed(main_w), Size::Fixed(CONTROL))
        .padding(Edges::xy(GUTTER, 0.0))
        .gap(SPACE_XL)
        .align(Align::Center);
    axis = axis
        .child(row().size(Size::Fixed(label_w), Size::Fixed(CONTROL_INNER)))
        .child(
            row()
                .size(Size::Fixed(track_w), Size::Fixed(CONTROL_INNER))
                .gap(0.0)
                .align(Align::Center)
                .child(text_line(
                    day_label(min_day),
                    FS_CAPTION,
                    muted(),
                    LINE_H_SMALL,
                ))
                .child(spacer())
                .child(text_line(day_label(mid), FS_CAPTION, muted(), LINE_H_SMALL))
                .child(spacer())
                .child(text_line(
                    day_label(max_day),
                    FS_CAPTION,
                    muted(),
                    LINE_H_SMALL,
                )),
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
            .fill(mix(muted(), t().surface, 10.0))
            .radius(RADIUS_SM);
        if let Some((start, end)) = span {
            let x = ((*start - min_day) as f32 / span_days * track_w).clamp(0.0, track_w);
            let w = ((*end - *start) as f32 / span_days * track_w).max(6.0);
            let w = w.min((track_w - x).max(6.0));
            let color = if *end < min_day + 3 { green() } else { blue() };
            bar = bar.child(
                row()
                    .size(Size::Fixed(w), Size::Fixed(12.0))
                    .fill(mix(color, t().surface, 60.0))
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
                    .size(Size::Fixed(main_w), Size::Fixed(CONTROL_LARGE))
                    .padding(Edges::xy(GUTTER, 0.0))
                    .gap(SPACE_XL)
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
