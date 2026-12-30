//! GFM tables (`comment-markdown-element-renderers.tsx:329`): a bordered `rounded-md` wrapper
//! with `max-w-full overflow-x-auto` around a table whose columns shrink to their longest word
//! before the table scrolls sideways.

use crate::markdown::inline_spans;
use crate::theme_tokens::{SPACE_MD, SPACE_SM};
use crate::view::chat::blocks::MarkdownCtx;
use crate::view::chat::code::stable_key_of;
use crate::view::chat::code_block::SCROLLBAR_STRIP;
use crate::view::chat::inline::{
    rich_line_boundaries_weighted, rich_line_weighted, wrap_inline_to_width,
};
use crate::view::chat::select::{self, Aligner, LineMeta};
use crate::view::chat::window::{Column, Items, MemoKey, MemoKind, Span, WHOLE_ROWS, memo};
use crate::view::prelude::*;
use crate::view::text::{distribute_table_widths, text_width};
use crate::view::theme::{FS_SMALL, RADIUS_MD, fg_body, fg_text, over, wash};
use crate::view::widgets::{blank, hairline};
use std::rc::Rc;

/// `px-2` on each side of a cell.
pub(super) const CELL_PAD_X: f32 = SPACE_MD;
/// Slack added to the measured text (rounding of the shaped width).
pub(super) const CELL_SLACK: f32 = 2.0;
pub(super) const LINE_H: f32 = 20.0;
/// `min-width: calc(var(--spacing) * 18)` on every `th`/`td`.
pub(super) const CELL_MIN_W: f32 = 72.0;
pub(super) const CELL_PAD_Y: f32 = SPACE_SM;

/// Column widths and the width of the whole table.
#[derive(Debug, PartialEq)]
pub(in crate::view) struct TableWidths {
    pub(in crate::view) columns: Vec<f32>,
    /// Sum of the columns: wider than the lane when the table scrolls sideways.
    pub(in crate::view) total: f32,
}

impl TableWidths {
    pub(in crate::view) fn overflows(&self, lane: f32) -> bool {
        self.total > lane + 0.5
    }
}

fn plain_text(cell: &str) -> String {
    inline_spans(cell)
        .into_iter()
        .map(|span| span.text)
        .collect::<String>()
}

/// Content-sized column widths for a `lane`-wide table. Columns start from the proportional
/// squeeze, never go below their longest word (a browser's `min-content`), and when even the
/// minimums do not fit the table keeps them and scrolls instead of breaking words.
pub(in crate::view) fn table_column_widths(
    headers: &[String],
    rows: &[Vec<String>],
    cols: usize,
    lane: f32,
) -> TableWidths {
    let pad = 2.0 * CELL_PAD_X;
    let mut natural = vec![CELL_MIN_W; cols];
    let mut longest_word = vec![0.0_f32; cols];
    for row in std::iter::once(headers).chain(rows.iter().map(Vec::as_slice)) {
        for (idx, cell) in row.iter().take(cols).enumerate() {
            let plain = plain_text(cell);
            natural[idx] = natural[idx].max(text_width(&plain, FS_SMALL, false) + pad + CELL_SLACK);
            for word in plain.split_whitespace() {
                longest_word[idx] =
                    longest_word[idx].max(text_width(word, FS_SMALL, false) + pad + CELL_SLACK);
            }
        }
    }
    let minimum: Vec<f32> = longest_word
        .iter()
        .zip(&natural)
        .map(|(word, natural)| word.min(*natural))
        .collect();
    let avail = lane.max(160.0);
    let min_total: f32 = minimum.iter().sum();
    if min_total >= avail {
        return TableWidths {
            total: min_total,
            columns: minimum,
        };
    }
    let mut columns = distribute_table_widths(&natural, avail);
    // Lift narrow columns to their longest word and take the difference from columns with slack.
    let deficit: f32 = columns
        .iter()
        .zip(&minimum)
        .map(|(width, min)| (min - width).max(0.0))
        .sum();
    if deficit > 0.0 {
        let slack: f32 = columns
            .iter()
            .zip(&minimum)
            .map(|(width, min)| (width - min).max(0.0))
            .sum();
        let take = if slack > 0.0 { deficit / slack } else { 0.0 };
        for (width, min) in columns.iter_mut().zip(&minimum) {
            *width = if *width < *min {
                *min
            } else {
                *width - (*width - min) * take
            };
        }
    }
    let total = columns.iter().sum();
    TableWidths { columns, total }
}

/// `border-border/50` of a cell.
fn cell_rule() -> Color {
    let b = t().border;
    wash(b, (f32::from(b.a) * 0.5) as u8)
}

/// A row's wrapped cells and its height.
struct RowText {
    cells: Vec<Vec<String>>,
    height: f32,
}

fn row_text(cells: &[String], widths: &TableWidths) -> RowText {
    let wrapped: Vec<Vec<String>> = widths
        .columns
        .iter()
        .enumerate()
        .map(|(idx, width)| {
            let cell = cells.get(idx).map_or("", String::as_str);
            let cell_w = (*width - 2.0 * CELL_PAD_X).max(24.0);
            wrap_inline_to_width(cell, FS_SMALL, cell_w, cell_w)
        })
        .collect();
    let lines = wrapped.iter().map(Vec::len).max().unwrap_or(1).max(1);
    RowText {
        cells: wrapped,
        height: lines as f32 * LINE_H + 2.0 * CELL_PAD_Y,
    }
}

/// The text of a whole table for a screen reader.
fn whole_text(headers: &[String], rows: &[Vec<String>]) -> String {
    let cells = || {
        headers
            .iter()
            .chain(rows.iter().flatten())
            .map(String::as_str)
    };
    let shape = [headers.len() as u64];
    let key = MemoKey::new(MemoKind::TableText, cells(), &shape);
    let cost = cells().map(str::len).sum();
    String::clone(&memo(key, cost, || {
        std::iter::once(headers)
            .chain(rows.iter().map(Vec::as_slice))
            .map(|row| {
                row.iter()
                    .map(|cell| plain_text(cell))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }))
}

/// Char offset of every cell (header first) in the table's plain text: cells tab-separated, rows
/// on their own lines, as `block_plain` joins them.
fn cell_starts<'a>(rows: impl Iterator<Item = &'a [String]>) -> Vec<Vec<usize>> {
    let mut at = 0;
    rows.map(|row| {
        let starts = row
            .iter()
            .map(|cell| {
                let start = at;
                at += plain_text(cell).chars().count() + 1;
                start
            })
            .collect();
        // The newline stands where the last cell's tab would; a row without cells has one too.
        at += usize::from(row.is_empty());
        starts
    })
    .collect()
}

/// Report the lines of one row for selection and find.
fn record_row(
    cells: &[String],
    text: &RowText,
    starts: &[usize],
    widths: &TableWidths,
    (item, top, bold): (usize, f32, bool),
) {
    let mut edge = 0.0_f32;
    for ((width, lines), (cell, &start)) in widths
        .columns
        .iter()
        .zip(&text.cells)
        .zip(cells.iter().zip(starts))
    {
        let plain: Rc<[char]> = plain_text(cell).chars().collect();
        let mut aligner = Aligner::resume(plain, false, 0);
        for (n, line) in lines.iter().enumerate() {
            let (drawn, xl) = rich_line_boundaries_weighted(line, FS_SMALL, bold);
            if let Some((from, edges)) = aligner.line(&drawn, &xl) {
                select::record(LineMeta {
                    item,
                    dy: top + CELL_PAD_Y + n as f32 * LINE_H,
                    h: LINE_H,
                    dx: edge + CELL_PAD_X,
                    msg: 0,
                    start: start + from,
                    len: edges.len() - 1,
                    edges,
                });
            }
        }
        edge += *width;
    }
}

/// Column widths and wrapped cells of a whole table.
struct TableLayout {
    widths: TableWidths,
    header: RowText,
    rows: Vec<RowText>,
}

fn table_layout(headers: &[String], rows: &[Vec<String>], lane: f32) -> Rc<TableLayout> {
    let mut shape = vec![u64::from(lane.to_bits()), headers.len() as u64];
    shape.extend(rows.iter().map(|row| row.len() as u64));
    let cells = || {
        headers
            .iter()
            .chain(rows.iter().flatten())
            .map(String::as_str)
    };
    let key = MemoKey::new(MemoKind::Table, cells(), &shape);
    let cost = cells().map(|cell| cell.len() * 3 + 64).sum();
    memo(key, cost, || {
        let widths = table_column_widths(headers, rows, headers.len().max(1), lane);
        TableLayout {
            header: row_text(headers, &widths),
            rows: rows.iter().map(|row| row_text(row, &widths)).collect(),
            widths,
        }
    })
}

/// One table row: a header row gets the `bg-muted/60` wash; every cell wraps to its column.
fn table_row(text: &RowText, header: bool, widths: &TableWidths, row_w: f32) -> El {
    let row_h = text.height;
    let mut row_el = row()
        .size(Size::Fixed(row_w), Size::Fixed(row_h))
        .align(Align::Start);
    if header {
        // `[&_th]:bg-muted/60`.
        let m = t().secondary;
        row_el = row_el.fill(wash(m, 153));
    }
    let mut edge = 0.0_f32;
    for (idx, (width, cell_lines)) in widths.columns.iter().zip(&text.cells).enumerate() {
        if idx > 0 {
            // Collapsed cell borders: a 1px rule on every column boundary.
            row_el = row_el.child(
                row()
                    .size(Size::Fixed(1.0), Size::Fixed(row_h))
                    .fill(cell_rule())
                    .absolute(edge.round(), 0.0),
            );
        }
        edge += *width;
        let text_w = (*width - 2.0 * CELL_PAD_X).max(24.0);
        let mut cell_col = col()
            .size(Size::Fixed(*width), Size::Fixed(row_h))
            .padding(Edges::xy(CELL_PAD_X, CELL_PAD_Y))
            .gap(0.0);
        for line in cell_lines {
            cell_col = cell_col.child(
                row()
                    .size(Size::Grow(1.0), Size::Fixed(LINE_H))
                    .align(Align::Center)
                    .child(rich_line_weighted(
                        line,
                        FS_SMALL,
                        if header { fg_text() } else { fg_body() },
                        text_w,
                        header,
                    )),
            );
        }
        row_el = row_el.child(cell_col);
    }
    row_el
}

pub(super) fn table_items(
    ctx: &MarkdownCtx<'_>,
    headers: &[String],
    rows: &[Vec<String>],
    seq: usize,
    prev_margin: f32,
    span: Span,
) -> Items {
    let chat_w = ctx.chat_w;
    let lane = (chat_w - 2.0).max(160.0);
    let layout = table_layout(headers, rows, lane);
    let widths = &layout.widths;
    let overflows = widths.overflows(lane);
    // A table that fits spans the whole box (the header wash runs under the 1px border); one that
    // overflows is as wide as its columns and scrolls inside the border.
    let row_w = if overflows { widths.total } else { chat_w };
    // Collapsed borders: a 1px rule under every row, one more pixel above each body row, and one
    // under the wrapper border (header 33, body rows 34, table 102 for two rows).
    let header_h = layout.header.height;
    let table_h = layout
        .rows
        .iter()
        .fold(1.0 + header_h + 1.0, |h, row| h + row.height + 2.0)
        .max(32.0);
    // Chromium reserves the sleek horizontal track below the table only while it overflows.
    let (outer_h, inset) = if overflows {
        (table_h + SCROLLBAR_STRIP + 2.0, 1.0)
    } else {
        (table_h + 2.0, 0.0)
    };
    let margin = ctx.wide_margin();
    let mut items = Column::new(span);
    // `my-3`: the previous block's trailing margin collapses into the top margin.
    if prev_margin < margin {
        items.push(margin - prev_margin, |_| blank(margin - prev_margin));
    }
    let table_item = items.len();
    items.push(outer_h, |seen| {
        // Lines are addressable only while the table is not scrolled sideways.
        let starts = (select::enabled() && !overflows)
            .then(|| cell_starts(std::iter::once(headers).chain(rows.iter().map(Vec::as_slice))));
        if let Some(starts) = starts.as_ref().and_then(|starts| starts.first()) {
            let place = (table_item, inset + 1.0, true);
            record_row(headers, &layout.header, starts, widths, place);
        }
        let mut body = col().gap(0.0);
        body = body
            .child(blank(1.0))
            .child(table_row(&layout.header, true, widths, row_w))
            .child(hairline(cell_rule(), 1.0));
        // Only the rows in view of a long table are built; the others keep their height.
        let windowed = layout.rows.len() > WHOLE_ROWS;
        let mut y = inset + 1.0 + header_h + 1.0;
        for (index, row_text) in layout.rows.iter().enumerate() {
            let row_h = row_text.height;
            let row_el = if !windowed || seen.hits(y + 1.0, row_h) {
                if let Some(starts) = starts.as_ref().and_then(|starts| starts.get(index + 1)) {
                    record_row(
                        &rows[index],
                        row_text,
                        starts,
                        widths,
                        (table_item, y + 1.0, false),
                    );
                }
                table_row(row_text, false, widths, row_w)
            } else {
                row().size(Size::Fixed(row_w), Size::Fixed(row_h))
            };
            y += row_h + 2.0;
            // No rule under the last row: the wrapper's border is right below it.
            let rule = if index + 1 == layout.rows.len() {
                blank(1.0)
            } else {
                hairline(cell_rule(), 1.0)
            };
            body = body.child(blank(1.0)).child(row_el).child(rule);
        }
        body = body.size(Size::Fixed(row_w), Size::Fixed(table_h));
        let inner = if overflows {
            let source = headers
                .iter()
                .chain(rows.iter().flatten())
                .map(String::as_str);
            col()
                .key(stable_key_of("table.scroll", source, "", seq))
                .scroll_x()
                .scroll_content_width(widths.total)
                .size(Size::Fixed(lane), Size::Fixed(table_h + SCROLLBAR_STRIP))
                .gap(0.0)
                .child(body)
        } else {
            body
        };
        // `border border-border/60`.
        let border = wash(t().border, (f32::from(t().border.a) * 0.6) as u8);
        let mut table = col()
            .size(Size::Fixed(chat_w), Size::Fixed(outer_h))
            .border(over(border, t().background), 1.0)
            .radius(RADIUS_MD)
            .clip()
            .padding(Edges::all(inset))
            .gap(0.0)
            .child(inner);
        // Rows that are not built are not there to read: the table says all of itself.
        if windowed {
            table = table.label(whole_text(headers, rows));
        }
        table
    });
    items.push(margin, |_| blank(margin));
    items.finish()
}
