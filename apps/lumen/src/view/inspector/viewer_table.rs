//! JSON / CSV / TSV table view and the metadata card shown when image pixels are not decoded
//! (a JPEG, GIF or WebP whose data failed to decode).

use crate::theme_tokens::fg_u8;
use crate::view::i18n::{tr, tr_args};
use crate::view::prelude::*;
use crate::view::text::{format_bytes, shorten};
use crate::view::theme::{ALPHA_EDGE, ALPHA_SOFT, ALPHA_TINT, SPACE_XL, SPACE_MD, SPACE_SM, SPACE_LG, SPACE_XS};
use crate::view::theme::{FS_SMALL, RADIUS_XS, accent, divider, fg_text, muted, sidebar_surface};
use crate::view::widgets::ElExt as _;
use crate::view::widgets::hairline;
use lumen_i18n::Arg;
use crate::view::theme::{LINE_H_SMALL};
use crate::view::theme::{CONTROL, CONTROL_COMPACT};

const TABLE_ROW_H: f32 = CONTROL_COMPACT;
/// Height of the toolbar above an editable grid.
const TABLE_TOOL_H: f32 = CONTROL;
/// Text box of a cell: 11.5px type on a 16px line, centred in the row.
const TABLE_CELL_H: f32 = LINE_H_SMALL;

/// One toolbar button of the editable table.
fn table_tool(state: &State, label: String, key: &str, enabled: bool) -> El {
    // The label is painted medium: measure the widest weight so it always fits.
    let text_w = crate::view::text::text_width_px(&label, FS_SMALL, true) + 1.0;
    let width = (text_w + 16.0).max(26.0);
    crate::view::widgets::press::Pressable::new(key, label.as_str())
        .frame(row())
        .size(Size::Fixed(width), Size::Fixed(CONTROL_COMPACT))
        .radius(RADIUS_XS)
        .center()
        .hover_wash(state)
        .child(
            El::text(label, FS_SMALL, if enabled { fg_text() } else { muted() })
                .medium()
                .size(Size::Fixed(text_w), Size::Fixed(LINE_H_SMALL)),
        )
}

/// Toolbar of the editable table: row and column actions, save and the raw view.
fn table_toolbar(state: &State, width: f32) -> El {
    let selected = state.table_selection().is_some();
    let dirty = state.inspector().editor.is_some_and(|editor| editor.dirty);
    let mut bar = row()
        .key("table.tools")
        .size(Size::Grow(1.0), Size::Fixed(TABLE_TOOL_H))
        .padding(Edges::xy(SPACE_MD, 0.0))
        .gap(SPACE_XS)
        .align(Align::Center);
    bar = bar
        .child(
            table_tool(state, tr("inspector.table.add_row"), "table.add_row", true).on_press(
                |s: &mut State| {
                    s.table_add_row();
                },
            ),
        )
        .child(
            table_tool(
                state,
                tr("inspector.table.add_column"),
                "table.add_column",
                true,
            )
            .on_press(|s: &mut State| {
                s.table_add_column();
            }),
        )
        .child(
            table_tool(
                state,
                tr("inspector.table.remove_row"),
                "table.remove_row",
                selected,
            )
            .on_press(|s: &mut State| {
                s.table_remove_row();
            }),
        )
        .child(
            table_tool(
                state,
                tr("inspector.table.remove_column"),
                "table.remove_column",
                selected,
            )
            .on_press(|s: &mut State| {
                s.table_remove_column();
            }),
        )
        .child(crate::view::widgets::spacer());
    if width >= 360.0 {
        bar = bar.child(
            table_tool(
                state,
                if dirty {
                    tr("inspector.viewer.save")
                } else {
                    tr("inspector.viewer.saved")
                },
                "table.save",
                dirty,
            )
            .on_press(|s: &mut State| {
                s.table_save();
            }),
        );
    }
    bar.child(
        table_tool(state, tr("inspector.viewer.raw"), "table.raw", true)
            .on_press(|s: &mut State| s.toggle_table_view()),
    )
}

/// Grid of columns and rows scrolled by the viewer's own scroll offset. CSV and TSV grids are
/// editable: cells select on press, Enter or typing edits, and a toolbar changes rows and columns.
pub(in crate::view) fn viewer_table_body(state: &State, width: f32, body_h: f32) -> El {
    let Some(viewer) = state.inspector().viewer else {
        return col().size(Size::Grow(1.0), Size::Fixed(body_h));
    };
    let data = match state.viewer_table_data() {
        Some(Ok(table)) => table,
        Some(Err(err)) => {
            return col()
                .size(Size::Grow(1.0), Size::Fixed(body_h))
                .padding(Edges::xy(SPACE_LG, SPACE_MD))
                .child(El::text(
                    tr_args(
                        "inspector.table.failed",
                        &[("error", Arg::Str(err.as_str()))],
                    ),
                    FS_SMALL,
                    muted(),
                ));
        }
        None => {
            return col().size(Size::Grow(1.0), Size::Fixed(body_h));
        }
    };
    let editable = state.table_cells_editable();
    let tool_h = if editable { TABLE_TOOL_H + 1.0 } else { 0.0 };
    let selection = state.table_selection().filter(|_| editable);
    let editing = state.table_cell_edit();
    // Body height less the 6px padding above and below and the 26px summary row.
    let view_h = (body_h - 38.0 - tool_h).max(40.0);
    let total_rows = 1 + data.rows.len();
    let total_h = total_rows as f32 * TABLE_ROW_H + 20.0;
    state.report_viewer_extent(&viewer.path, total_h, view_h);
    let max_scroll = (total_h - view_h).max(0.0);
    let scroll_top = state.scroll().viewer_scroll.clamp(0.0, max_scroll);
    let inner_w = (width - 28.0).max(80.0);
    // Columns share the width evenly, with a readable minimum; extra columns scroll off.
    let col_count = data.columns.len().max(1);
    let col_w = (inner_w / col_count as f32).floor().clamp(72.0, 220.0);
    let visible_cols = ((inner_w / col_w).floor() as usize).max(1).min(col_count);
    // The window of columns follows the selection when the grid is wider than the pane.
    let first_col = selection
        .map_or(0, |(_, column)| (column + 1).saturating_sub(visible_cols))
        .min(col_count - visible_cols);
    let cell = |text: &str, w: f32, bold: bool, color: Color| -> El {
        let el = El::text(
            crate::view::text::fit_text(&shorten(text, 48), FS_SMALL, w, bold),
            FS_SMALL,
            color,
        )
        .size(Size::Fixed(w), Size::Fixed(TABLE_CELL_H));
        if bold { el.medium() } else { el }
    };
    // A cell being typed into: the text and a caret in an accent frame.
    let editor_cell = |view: &crate::state::CellEditView, w: f32| -> El {
        let before: String = view.text.chars().take(view.caret).collect();
        let after: String = view.text.chars().skip(view.caret).collect();
        let budget = (w - 12.0).max(24.0);
        let shown_before = crate::view::text::fit_text(&before, FS_SMALL, budget, true);
        let shown_after = crate::view::text::fit_text(
            &after,
            FS_SMALL,
            (budget - crate::view::text::text_width_px(&shown_before, FS_SMALL, false)).max(8.0),
            false,
        );
        row()
            .key("table.cell.edit")
            .role("text")
            .label(tr("inspector.table.edit_cell"))
            .focusable(true)
            .size(Size::Fixed(w), Size::Fixed(TABLE_CELL_H + 4.0))
            .border(accent(), 1.0)
            .radius(RADIUS_XS)
            .fill(sidebar_surface())
            .padding(Edges::xy(SPACE_XS, 0.0))
            .align(Align::Center)
            .child(El::text(shown_before.clone(), FS_SMALL, fg_text()).size(
                Size::Fixed(
                    crate::view::text::text_width_px(&shown_before, FS_SMALL, false) + 1.0,
                ),
                Size::Fixed(TABLE_CELL_H),
            ))
            .child(
                col()
                    .size(Size::Fixed(1.0), Size::Fixed(14.0))
                    .fill(accent()),
            )
            .child(El::text(shown_after.clone(), FS_SMALL, fg_text()).size(
                Size::Fixed(
                    crate::view::text::text_width_px(&shown_after, FS_SMALL, false) + 1.0,
                ),
                Size::Fixed(TABLE_CELL_H),
            ))
    };
    let first_row =
        ((scroll_top / TABLE_ROW_H).floor().max(0.0) as usize).min(total_rows.saturating_sub(1));
    let last_row = ((((scroll_top + view_h) / TABLE_ROW_H).ceil() as usize) + 2).min(total_rows);
    let mut rows: Vec<El> = Vec::new();
    for row_index in first_row..last_row {
        let y = row_index as f32 * TABLE_ROW_H - scroll_top;
        let mut line = row()
            .key(format!("table.row.{row_index}"))
            .size(Size::Fixed(inner_w), Size::Fixed(TABLE_ROW_H))
            .absolute(0.0, y)
            .padding(Edges::xy(SPACE_XS, 0.0))
            .gap(0.0)
            .align(Align::Center);
        if row_index == 0 {
            line = line.fill(fg_u8(ALPHA_EDGE));
        } else if row_index % 2 == 0 {
            line = line.fill(fg_u8(ALPHA_SOFT));
        }
        for column in first_col..first_col + visible_cols {
            let is_selected = selection == Some((row_index, column));
            let text = if row_index == 0 {
                data.columns.get(column).map(String::as_str)
            } else {
                data.rows
                    .get(row_index - 1)
                    .and_then(|values| values.get(column))
                    .map(String::as_str)
            };
            let Some(text) = text else { continue };
            if let Some(view) = editing
                .as_ref()
                .filter(|view| (view.row, view.column) == (row_index, column))
            {
                line = line.child(editor_cell(view, col_w - 4.0));
                continue;
            }
            let color = if row_index == 0 {
                fg_text()
            } else if text.is_empty() {
                muted()
            } else {
                fg_text()
            };
            let key = if row_index == 0 {
                format!("table.head.{column}")
            } else {
                format!("table.cell.{}.{column}", row_index - 1)
            };
            let mut text_el = cell(text, col_w - 12.0, row_index == 0, color);
            text_el = text_el.key(format!("{key}.text"));
            if editable {
                let mut holder =
                    crate::view::widgets::press::Pressable::new(key, shorten(text, 24))
                        .frame(row())
                        .checked(is_selected)
                        .size(Size::Fixed(col_w - 4.0), Size::Fixed(TABLE_ROW_H))
                        .radius(RADIUS_XS)
                        .padding(Edges::xy(SPACE_XS, 0.0))
                        .align(Align::Center);
                if is_selected {
                    holder = holder.border(accent(), 1.0).fill(fg_u8(ALPHA_TINT));
                }
                line = line.child(
                    holder
                        .child(text_el)
                        .on_press(move |s: &mut State| s.table_select(row_index, column)),
                );
            } else {
                line = line.child(
                    El::text(
                        crate::view::text::fit_text(
                            &shorten(text, 48),
                            FS_SMALL,
                            col_w - 8.0,
                            false,
                        ),
                        FS_SMALL,
                        color,
                    )
                    .key(key)
                    .size(Size::Fixed(col_w - 8.0), Size::Fixed(TABLE_CELL_H)),
                );
                if row_index == 0 {
                    // Header text of a read-only grid is bold.
                }
            }
        }
        rows.push(line);
    }
    let mut grid = col()
        .key("table.body")
        .role("table")
        .label(tr("inspector.table.title"))
        .size(Size::Fixed(inner_w), Size::Fixed(view_h))
        .clip()
        .children(rows);
    if data.truncated {
        grid = grid.child(
            El::text(
                tr_args(
                    "a11y_i18n.plural.inspector.table.truncated_hint",
                    &[("n", Arg::Usize(data.rows.len()))],
                ),
                FS_SMALL,
                muted(),
            )
            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL))
            .padding(Edges::xy(SPACE_SM, 0.0)),
        );
    }
    let extra_note = if col_count > visible_cols {
        tr_args(
            "a11y_i18n.plural.inspector.table.extra_cols",
            &[
                ("visible", Arg::Usize(visible_cols)),
                ("total", Arg::Usize(col_count)),
            ],
        )
    } else {
        String::new()
    };
    let mut body = col()
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .padding(Edges::xy(0.0, SPACE_SM));
    if editable {
        body = body
            .child(table_toolbar(state, width))
            .child(hairline(divider(), 1.0));
    }
    body.child(
        row()
            .key("table.summary")
            .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT))
            .padding(Edges::xy(SPACE_LG, 0.0))
            .gap(SPACE_SM)
            .align(Align::Center)
            .child(
                El::text(
                    tr_args(
                        "inspector.table.summary",
                        &[
                            ("cols", Arg::Usize(col_count)),
                            ("rows", Arg::Usize(data.rows.len())),
                            ("extra", Arg::Str(&extra_note)),
                            (
                                "truncated",
                                Arg::Str(&if data.truncated {
                                    tr("inspector.table.truncated")
                                } else {
                                    String::new()
                                }),
                            ),
                        ],
                    ),
                    FS_SMALL,
                    muted(),
                )
                .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
            ),
    )
    .child(grid)
}

/// Metadata card for images whose pixels were not decoded: format, dimensions, detail and size.
pub(in crate::view) fn viewer_image_metadata(
    format: &str,
    dimensions: Option<&str>,
    detail: Option<&str>,
    size: u64,
    width: f32,
    body_h: f32,
) -> El {
    let mut card = col()
        .key("viewer.image.meta")
        .role("img")
        .label(tr_args(
            "inspector.table.image_meta",
            &[("format", Arg::Str(format))],
        ))
        .size(
            Size::Fixed((width - 32.0).clamp(120.0, 360.0)),
            Size::Fixed(168.0),
        )
        .fill(sidebar_surface())
        .border(divider(), 1.0)
        .radius(RADIUS_XS)
        .padding(Edges::xy(SPACE_LG, SPACE_LG))
        .gap(SPACE_XS);
    card = card
        .child(
            El::text(
                tr_args(
                    "inspector.table.image_title",
                    &[("format", Arg::Str(format))],
                ),
                FS_SMALL,
                fg_text(),
            )
            .medium()
            .size(Size::Grow(1.0), Size::Fixed(CONTROL_COMPACT)),
        )
        .child(
            El::text(
                format!(
                    "{} · {}{}",
                    dimensions
                        .map_or_else(|| tr("inspector.table.dimensions_unknown"), str::to_owned),
                    format_bytes(size),
                    detail.map_or_else(String::new, |d| format!(" · {d}"))
                ),
                FS_SMALL,
                accent(),
            )
            .key("viewer.image.dims")
            .size(Size::Grow(1.0), Size::Fixed(LINE_H_SMALL)),
        )
        .child(
            El::text(tr("inspector.table.no_decoder"), FS_SMALL, muted())
                .size(Size::Grow(1.0), Size::Fixed(56.0)),
        );
    let card_w = (width - 32.0).clamp(120.0, 360.0);
    let card_h = 168.0_f32.min((body_h - 16.0).max(60.0));
    row()
        .key("viewer.image.card")
        .size(Size::Grow(1.0), Size::Fixed(body_h))
        .center()
        .padding(Edges::xy(SPACE_XL, SPACE_MD))
        .child(card.size(Size::Fixed(card_w), Size::Fixed(card_h)))
}
