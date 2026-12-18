//! Spans, motions landing on text and visual geometry for operators.

use std::ops::Range;

use super::super::super::buffer::Buffer;
use super::super::super::motion::{self, Landing, Motion};
use super::super::super::register::{Kind, Reg};
use super::super::super::{Mode, VisualKind};
use super::super::normal::Op;
use super::super::{Cx, Vim, Visual, VisualShape};

/// The text an operator works on.
#[derive(Clone, Debug)]
pub(in crate::vim::engine) struct Span {
    pub(in crate::vim::engine) start: usize,
    pub(in crate::vim::engine) end: usize,
    pub(in crate::vim::engine) linewise: bool,
    /// One range per row of a visual block.
    pub(in crate::vim::engine) rows: Option<Vec<Range<usize>>>,
    /// Deletes by motions like `%` and `}` go to register 1 even when small.
    pub(in crate::vim::engine) numbered: bool,
}

impl Span {
    pub(in crate::vim::engine) fn chars(start: usize, end: usize) -> Self {
        Self {
            start,
            end,
            linewise: false,
            rows: None,
            numbered: false,
        }
    }

    pub(in crate::vim::engine) fn lines(start: usize, end: usize) -> Self {
        Self {
            linewise: true,
            ..Self::chars(start, end)
        }
    }
}

/// The span from `from` to a motion's landing, with Vim's rules for exclusive motions
/// (`:help exclusive`, `:help exclusive-linewise`).
pub(in crate::vim::engine) fn span_for(
    buf: &Buffer,
    from: usize,
    landing: Landing,
    motion: Motion,
) -> Span {
    let (a, b) = (from.min(landing.offset), from.max(landing.offset));
    let numbered = matches!(
        motion,
        Motion::MatchPair
            | Motion::ParagraphForward
            | Motion::ParagraphBack
            | Motion::SearchNext { .. }
    );
    if landing.linewise {
        let end = buf.after_line(b);
        return Span {
            numbered,
            ..Span::lines(buf.line_start(a), end)
        };
    }
    let mut end = b;
    if landing.inclusive && buf.char_at(end).is_some_and(|c| c != '\n') {
        end = buf.next_offset(end);
    }
    if !landing.inclusive && end > a && end > 0 && end == buf.line_start(end) && end <= buf.len() {
        if a <= buf.first_nonblank(buf.line_start(a)) {
            return Span {
                numbered,
                ..Span::lines(buf.line_start(a), end)
            };
        }
        end -= 1;
    }
    Span {
        numbered,
        ..Span::chars(a, end)
    }
}

/// `w` as an operator's motion. Mirrors Vim's `fwd_word(eol = TRUE)`: the last word stops at the
/// end of its line, and from an empty line the motion reaches the next line's start (which makes
/// `dw` delete the empty line, `:help word`, "Another special case").
pub(in crate::vim::engine) fn word_for_operator(
    buf: &Buffer,
    from: usize,
    count: usize,
    big: bool,
) -> Option<Landing> {
    // Step one position like Vim's inc(): returns the new offset and whether a line was crossed
    // (1) or the end of line reached (2). `None` at the end of the buffer.
    let inc = |at: usize| -> Option<(usize, u8)> {
        if buf.char_at(at).is_some_and(|c| c != '\n') {
            let next = buf.next_offset(at);
            Some((
                next,
                if buf.char_at(next).is_none_or(|c| c == '\n') {
                    2
                } else {
                    0
                },
            ))
        } else if buf.line_end(at) + 1 < buf.len()
            || (buf.line_end(at) < buf.len()
                && !buf.text.ends_with('\n')
                && buf.line_end(at) < buf.len()
                && buf.line_of(at) + 1 < buf.line_count())
        {
            Some((buf.line_end(at) + 1, 1))
        } else {
            None
        }
    };
    let cls = |at: usize| buf.char_at(at).map_or(0, |c| motion::class(c, big));
    let end_of_buffer = buf.len();
    let landing = |offset: usize| {
        Some(Landing {
            offset,
            linewise: false,
            inclusive: false,
            jump: false,
            vertical: false,
            to_end: false,
            wrapped: false,
        })
    };
    let mut at = from;
    for remaining in (0..count).rev() {
        let last = remaining == 0;
        let sclass = cls(at);
        let Some((next, crossed)) = inc(at) else {
            return landing(end_of_buffer);
        };
        at = next;
        if crossed >= 1 && last {
            return landing(at);
        }
        if sclass != 0 {
            while cls(at) == sclass {
                let Some((next, crossed)) = inc(at) else {
                    return landing(end_of_buffer);
                };
                at = next;
                if crossed >= 1 && last {
                    return landing(at);
                }
            }
        }
        while cls(at) == 0 {
            if at == buf.line_start(at) && buf.char_at(at).is_none_or(|c| c == '\n') {
                break;
            }
            let Some((next, _)) = inc(at) else {
                return landing(end_of_buffer);
            };
            at = next;
        }
    }
    landing(at)
}

/// Last character of the word under `from` (`cw` changes up to here).
pub(in crate::vim::engine) fn word_end_here(buf: &Buffer, from: usize, big: bool) -> usize {
    let Some(ch) = buf.char_at(from) else {
        return from;
    };
    let kind = motion::class(ch, big);
    let mut at = from;
    loop {
        let next = buf.next_offset(at);
        match buf.char_at(next) {
            Some(c) if c != '\n' && motion::class(c, big) == kind => at = next,
            _ => return at,
        }
    }
}

/// Spans a visual selection covers: one for char/line, one per row for a block.
pub(in crate::vim::engine) fn visual_spans(buf: &Buffer, visual: Visual) -> Vec<Range<usize>> {
    let (a, b) = (visual.anchor.min(buf.len()), buf.cursor.min(buf.len()));
    let (lo, hi) = (a.min(b), a.max(b));
    match visual.kind {
        VisualKind::Char => {
            // The break that ends the last line is no line break: nothing follows to join.
            let end = if hi < buf.len() && !(buf.char_at(hi) == Some('\n') && hi + 1 == buf.len()) {
                buf.next_offset(hi)
            } else {
                hi
            };
            std::iter::once(lo..end).collect()
        }
        VisualKind::Line => {
            let end = buf.after_line(hi);
            std::iter::once(buf.line_start(lo)..end).collect()
        }
        VisualKind::Block => {
            let (ca, cb) = (buf.column(a), buf.column(b));
            let (c1, c2) = (ca.min(cb), ca.max(cb));
            let (l1, l2) = (buf.line_of(lo), buf.line_of(hi));
            (l1..=l2)
                .map(|line| {
                    let start = buf.offset_of_line(line);
                    let from = buf.at_column(start, c1);
                    let to = if visual.to_end {
                        buf.line_end(start)
                    } else {
                        buf.at_column(start, c2 + 1)
                    };
                    from..to.max(from)
                })
                .collect()
        }
    }
}

/// Smallest and largest offset of the selection (end exclusive).
pub(in crate::vim::engine) fn visual_bounds(
    buf: &Buffer,
    visual: Option<Visual>,
) -> (usize, usize) {
    let Some(visual) = visual else {
        return (buf.cursor, buf.cursor);
    };
    let spans = visual_spans(buf, visual);
    let start = spans.iter().map(|s| s.start).min().unwrap_or(buf.cursor);
    let end = spans.iter().map(|s| s.end).max().unwrap_or(buf.cursor);
    (start, end)
}

/// Put the engine in a Visual selection the shape of `shape`, starting at the cursor (`.` after a
/// visual operator).
pub(in crate::vim::engine) fn reselect_shape(vim: &mut Vim, shape: VisualShape, cx: &mut Cx<'_>) {
    let buf = &mut *cx.buf;
    let anchor = buf.cursor;
    let line = buf.line_of(anchor);
    let last = buf.line_count().saturating_sub(1);
    let end_line = (line + shape.lines.saturating_sub(1)).min(last);
    let end_start = buf.offset_of_line(end_line);
    let cursor = match shape.kind {
        VisualKind::Line => end_start,
        VisualKind::Char if shape.lines <= 1 => {
            let mut at = anchor;
            for _ in 1..shape.columns {
                let next = buf.next_offset(at);
                if buf.char_at(next).is_none_or(|c| c == '\n') {
                    break;
                }
                at = next;
            }
            at
        }
        VisualKind::Char => buf.at_column(end_start, shape.columns.saturating_sub(1)),
        VisualKind::Block => {
            let col = buf.column(anchor) + shape.columns.saturating_sub(1);
            buf.at_column(end_start, col)
        }
    };
    buf.cursor = cursor;
    vim.mode = Mode::Visual(shape.kind);
    vim.visual = Some(Visual {
        anchor,
        kind: shape.kind,
        to_end: shape.to_end,
    });
}

/// A charwise delete over several lines that starts in the indent and ends at a line's end
/// becomes linewise (Vim's `op_delete`, `:help d`).
pub(in crate::vim::engine) fn promote_linewise(buf: &Buffer, span: Span) -> Span {
    if span.linewise || span.rows.is_some() || span.end <= span.start {
        return span;
    }
    let multi = buf.text[span.start..span.end].contains('\n');
    let start_line = buf.line_start(span.start);
    let in_indent = buf.text[start_line..span.start]
        .chars()
        .all(|c| c == ' ' || c == '\t');
    let end_line_end = buf.line_end(span.end.saturating_sub(usize::from(
        span.end > span.start && buf.char_before(span.end) == Some('\n'),
    )));
    let rest = if span.end <= end_line_end {
        &buf.text[span.end..end_line_end]
    } else {
        ""
    };
    if multi && in_indent && rest.trim().is_empty() && buf.char_before(span.end) != Some('\n') {
        let end = (end_line_end + 1).min(buf.len());
        return Span {
            numbered: span.numbered,
            ..Span::lines(start_line, end)
        };
    }
    span
}

pub(in crate::vim::engine) fn span_text(buf: &Buffer, span: &Span) -> Reg {
    if let Some(rows) = &span.rows {
        let text: Vec<&str> = rows.iter().map(|r| &buf.text[r.clone()]).collect();
        return Reg {
            text: text.join("\n"),
            kind: Kind::Block,
        };
    }
    let text = &buf.text[span.start..span.end];
    if span.linewise {
        Reg::lines(text)
    } else {
        Reg::chars(text)
    }
}

pub(in crate::vim::engine) fn lines_in(buf: &Buffer, span: &Span) -> usize {
    match &span.rows {
        Some(rows) => rows.len(),
        None => {
            let text = &buf.text[span.start..span.end];
            text.matches('\n').count() + usize::from(!text.ends_with('\n') && !text.is_empty())
        }
    }
}

/// An indent of `columns` columns made of tabs and spaces.
pub(in crate::vim::engine) fn indent_of(columns: usize, expand: bool, tabstop: usize) -> String {
    if expand || tabstop == 0 {
        " ".repeat(columns)
    } else {
        format!(
            "{}{}",
            "\t".repeat(columns / tabstop),
            " ".repeat(columns % tabstop)
        )
    }
}

pub(in crate::vim::engine) fn indent_columns(line: &str, tabstop: usize) -> usize {
    let mut cols = 0;
    for ch in line.chars() {
        match ch {
            ' ' => cols += 1,
            '\t' => cols += tabstop - cols % tabstop,
            _ => break,
        }
    }
    cols
}

pub(in crate::vim::engine) fn leading_blank(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

pub(in crate::vim::engine) fn rot13(ch: char) -> char {
    match ch {
        'a'..='z' => char::from((ch as u8 - b'a' + 13) % 26 + b'a'),
        'A'..='Z' => char::from((ch as u8 - b'A' + 13) % 26 + b'A'),
        other => other,
    }
}

pub(in crate::vim::engine) fn toggle(ch: char) -> String {
    if ch.is_lowercase() {
        ch.to_uppercase().collect()
    } else {
        ch.to_lowercase().collect()
    }
}

/// A linewise span that touches a closed fold takes the whole fold (`:help fold-behavior`).
pub(in crate::vim::engine) fn include_folds(buf: &Buffer, span: Span, op: Op) -> Span {
    if !span.linewise || span.rows.is_some() || op == Op::Fold || !buf.has_folds() {
        return span;
    }
    let first = buf.line_of(span.start);
    let last = buf.line_of(span.end.saturating_sub(1).max(span.start));
    let first = buf.closed_fold(first).map_or(first, |fold| fold.0);
    let last = buf.closed_fold(last).map_or(last, |fold| fold.1);
    let start = buf.offset_of_line(first);
    let end = buf.after_line(buf.offset_of_line(last));
    Span {
        start,
        end: end.max(span.end.min(buf.len())).max(start),
        ..span
    }
}

/// Set the `'[` and `']` marks around `span` (the last character of it for the end, as Vim does).
pub(in crate::vim::engine) fn mark_span(buf: &mut Buffer, span: &Span) {
    let first = span
        .rows
        .as_ref()
        .and_then(|rows| rows.first())
        .map_or(span.start, |r| r.start);
    let last_end = span
        .rows
        .as_ref()
        .and_then(|rows| rows.last())
        .map_or(span.end, |r| r.end);
    let start = if span.linewise {
        buf.line_start(first)
    } else {
        first
    };
    let end = if span.linewise {
        buf.last_char_of_line(last_end.saturating_sub(1).max(start))
    } else if last_end > first {
        buf.prev_offset(last_end)
    } else {
        first
    };
    buf.set_mark('[', start);
    buf.set_mark(']', end);
}

/// Set `'[` and `']` over the lines `first..=last` (0-based): column 0 to the last character.
pub(in crate::vim::engine) fn mark_lines(buf: &mut Buffer, first: usize, last: usize) {
    let start = buf.offset_of_line(first);
    let end = buf.last_char_of_line(buf.offset_of_line(last));
    buf.set_mark('[', start);
    buf.set_mark(']', end);
}
