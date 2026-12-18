//! Text insertion, deletion and visual shapes: the pure parts of put, join and replace.

use super::super::super::VisualKind;
use super::super::super::buffer::Buffer;
use super::super::super::register::{Kind, Reg};
use super::super::{Visual, VisualShape};
use super::spans::{Span, visual_spans};

/// Insert a register's text relative to the cursor (the core of every put).
pub(in crate::vim::engine) fn paste_content(
    buf: &mut Buffer,
    content: &Reg,
    before: bool,
    count: usize,
    cursor_after: bool,
) {
    let count = count.max(1);
    match content.kind {
        Kind::Char => {
            if content.text.is_empty() {
                // Nothing to put (an empty `yit`): Vim leaves the cursor alone.
                return;
            }
            let mut at = buf.cursor;
            if !before && buf.char_at(at).is_some_and(|c| c != '\n') {
                at = buf.next_offset(at);
            }
            let text = content.text.repeat(count);
            buf.insert(at, &text);
            buf.set_mark('[', at);
            buf.set_mark(']', buf.prev_offset(at + text.len()));
            buf.cursor = if cursor_after {
                at + text.len()
            } else if text.contains('\n') {
                at
            } else {
                buf.prev_offset(at + text.len())
            };
        }
        Kind::Line => {
            let text = content.text.repeat(count);
            // Lines go before the first or after the last line of a closed fold.
            let line = buf.line_of(buf.cursor);
            let (fold_first, fold_last) = buf.closed_fold(line).unwrap_or((line, line));
            let start = buf.offset_of_line(fold_first);
            let end = buf.line_end(buf.offset_of_line(fold_last));
            let first_new;
            if before {
                first_new = start;
                buf.insert(start, &text);
                buf.cursor = if cursor_after {
                    start + text.len()
                } else {
                    buf.first_nonblank(start)
                };
            } else if end >= buf.len() {
                // The last line has no break after it: add one, keep the file's ending as it was.
                let body = text.strip_suffix('\n').unwrap_or(&text);
                let ends_with_newline = buf.text.ends_with('\n');
                let insert = if ends_with_newline {
                    // Cannot happen for a last line, but keep the text well formed.
                    text.clone()
                } else {
                    format!("\n{body}")
                };
                buf.insert(end, &insert);
                let first = if ends_with_newline { end } else { end + 1 };
                first_new = first;
                buf.cursor = if cursor_after {
                    // No line follows: the cursor rests at the start of the last line.
                    buf.last_line_start()
                } else {
                    buf.first_nonblank(first)
                };
            } else {
                let at = end + 1;
                first_new = at;
                buf.insert(at, &text);
                buf.cursor = if cursor_after {
                    if at + text.len() >= buf.len() {
                        // No line follows: the cursor rests at the start of the last line.
                        buf.last_line_start()
                    } else {
                        at + text.len()
                    }
                } else {
                    buf.first_nonblank(at)
                };
            }
            let first_line = buf.line_of(first_new.min(buf.len()));
            let last_line = first_line + text.matches('\n').count().saturating_sub(1);
            buf.set_mark('[', first_new.min(buf.len()));
            let last_start = buf.offset_of_line(last_line);
            buf.set_mark(']', buf.last_char_of_line(last_start));
        }
        Kind::Block => {
            let rows: Vec<&str> = content.text.split('\n').collect();
            let width = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0);
            let line = buf.line_of(buf.cursor);
            let mut col = buf.column(buf.cursor);
            if !before && buf.char_at(buf.cursor).is_some_and(|c| c != '\n') {
                col += 1;
            }
            let top_left = (line, col);
            for (i, row) in rows.iter().enumerate() {
                let line_no = line + i;
                if line_no >= buf.line_count() {
                    let end = buf.len();
                    let sep = if buf.text.ends_with('\n') || buf.is_empty() {
                        ""
                    } else {
                        "\n"
                    };
                    buf.insert(end, &format!("{sep}\n"));
                    if sep.is_empty() && !buf.is_empty() {
                        // `insert` above added a blank line after the final newline.
                    }
                }
                let start = buf.offset_of_line(line_no);
                let end = buf.line_end(start);
                let have = buf.text[start..end].chars().count();
                let mut piece = String::new();
                if have < col {
                    piece.push_str(&" ".repeat(col - have));
                }
                let padded = if buf.at_column(start, col) < buf.line_end(start) {
                    format!("{row:<width$}")
                } else {
                    (*row).to_owned()
                };
                for _ in 0..count {
                    piece.push_str(&padded);
                }
                let at = buf
                    .at_column(start, col)
                    .max(if have < col { end } else { 0 });
                buf.insert(at.min(buf.len()), &piece);
            }
            let start = buf.offset_of_line(top_left.0);
            buf.cursor = buf.at_column(start, top_left.1);
            buf.set_mark('[', buf.cursor);
            let bottom = buf.offset_of_line(line + rows.len().saturating_sub(1));
            let right = buf.at_column(bottom, top_left.1 + width * count);
            buf.set_mark(
                ']',
                if right > bottom {
                    buf.prev_offset(right)
                } else {
                    right
                },
            );
        }
    }
}

/// The deletion itself, with Vim's cursor rules.
pub(in crate::vim::engine) fn delete_span(buf: &mut Buffer, span: &Span) {
    if let Some(rows) = &span.rows {
        let first = rows.first().map_or(0, |r| r.start);
        for row in rows.iter().rev() {
            buf.delete(row.clone());
        }
        buf.cursor = first.min(buf.len());
        return;
    }
    if span.linewise {
        let mut start = span.start;
        let end = span.end.min(buf.len());
        if end >= buf.len() && start > 0 && !buf.text[..end].ends_with('\n') {
            start -= 1;
        } else if end >= buf.len() && start > 0 {
            // Deleting the tail lines: nothing before them changes.
        }
        buf.delete(start..end);
        let line = buf.line_of(start.min(buf.len()));
        let last = buf.line_count().saturating_sub(1);
        let target = buf.offset_of_line(line.min(last));
        buf.cursor = buf.first_nonblank(target);
        return;
    }
    buf.delete(span.start..span.end);
    buf.cursor = span.start.min(buf.len());
}

pub(in crate::vim::engine) fn shape_of_visual(buf: &Buffer, visual: Visual) -> VisualShape {
    shape_of(buf, visual, &Span::chars(0, 0))
}

pub(in crate::vim::engine) fn shape_of(buf: &Buffer, visual: Visual, span: &Span) -> VisualShape {
    let spans = visual_spans(buf, visual);
    let lines = match visual.kind {
        VisualKind::Block => spans.len(),
        _ => {
            let lo = spans.first().map_or(0, |s| s.start);
            let hi = spans.last().map_or(0, |s| s.end);
            buf.line_starts_in(lo..hi.max(lo)).len().max(1)
        }
    };
    let first = spans.first().cloned().unwrap_or(0..0);
    let columns = match visual.kind {
        VisualKind::Line => 0,
        VisualKind::Char if lines <= 1 => buf.text[first].chars().count(),
        VisualKind::Char => spans.last().map_or(0, |last| {
            let hi = buf.prev_offset(last.end.max(1));
            buf.column(hi) + 1
        }),
        VisualKind::Block => buf.text[first].chars().count().max(1),
    };
    let _ = span;
    VisualShape {
        kind: visual.kind,
        lines,
        columns,
        to_end: visual.to_end,
    }
}
