//! Transcript text selection, view side.
//!
//! State owns the selection (`State::selection_*`); the view's job is the geometry. Every text
//! builder that draws a selectable line records a [`LineMeta`] (which item of its message, where
//! in the item, which chars of the message's plain text and the x of every char boundary) while
//! the visible messages are built. `TranscriptLayout::slice` then turns the records into window
//! coordinates for `State::report_selectable_lines` and paints the selected span of each line.
//!
//! Offsets count chars of `State::message_plain_text`: assistant text goes through
//! `plain_message` (inline markers removed, blocks joined by a blank line), every other message is
//! its raw text. A drawn line holds the text of that string minus whitespace the wrap collapsed,
//! so [`Aligner`] walks the plain text in step with the lines and maps each of their chars back.

use std::cell::{Cell, RefCell};

use crate::state::SelectableLine;
use crate::theme_tokens::mix;
use crate::view::prelude::*;

/// One drawn line of selectable text, relative to its message item.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::view) struct LineMeta {
    /// Index of the item (in the message's item list) the line belongs to.
    pub item: usize,
    /// Top of the line inside the item and its height.
    pub dy: f32,
    pub h: f32,
    /// Left of the line, relative to the transcript column.
    pub dx: f32,
    pub msg: usize,
    /// First char in the message's plain text, and chars covered.
    pub start: usize,
    pub len: usize,
    /// X of every char boundary (`len + 1`), relative to `dx`.
    pub edges: Vec<f32>,
}

thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static SINK: RefCell<Vec<LineMeta>> = const { RefCell::new(Vec::new()) };
    static OUT: RefCell<Vec<LineMeta>> = const { RefCell::new(Vec::new()) };
}

/// Recording costs an alignment per line, so only the build that feeds the viewport turns it on.
pub(in crate::view) fn set_enabled(on: bool) {
    ENABLED.with(|flag| flag.set(on));
    if !on {
        SINK.with(|sink| sink.borrow_mut().clear());
    }
}

pub(in crate::view) fn enabled() -> bool {
    ENABLED.with(Cell::get)
}

pub(in crate::view) fn mark() -> usize {
    SINK.with(|sink| sink.borrow().len())
}

pub(in crate::view) fn record(meta: LineMeta) {
    SINK.with(|sink| sink.borrow_mut().push(meta));
}

/// Re-base the records made since `mark` into the enclosing list: items move by `item_base`, plain
/// offsets by `start_base`.
pub(in crate::view) fn shift(mark: usize, item_base: usize, start_base: usize) {
    SINK.with(|sink| {
        for meta in sink.borrow_mut().iter_mut().skip(mark) {
            meta.item += item_base;
            meta.start += start_base;
        }
    });
}

/// Records since `mark` belong to message `msg`: take them out of the sink.
pub(in crate::view) fn finish_message(mark: usize, msg: usize) -> Vec<LineMeta> {
    SINK.with(|sink| {
        let mut sink = sink.borrow_mut();
        let at = mark.min(sink.len());
        let mut taken = sink.split_off(at);
        for meta in &mut taken {
            meta.msg = msg;
        }
        taken
    })
}

/// Hand a message's lines to the slicer (replaces the previous message's).
pub(in crate::view) fn stash(lines: Vec<LineMeta>) {
    OUT.with(|out| *out.borrow_mut() = lines);
}

pub(in crate::view) fn take_stash() -> Vec<LineMeta> {
    OUT.with(|out| std::mem::take(&mut *out.borrow_mut()))
}

/// Walks a block's plain text line by line.
pub(in crate::view) struct Aligner {
    plain: Vec<char>,
    cursor: usize,
    /// Code keeps its indentation: only line breaks are skipped between lines.
    keep_indent: bool,
}

impl Aligner {
    pub(in crate::view) fn new(plain: &str, keep_indent: bool) -> Self {
        Self {
            plain: plain.chars().collect(),
            cursor: 0,
            keep_indent,
        }
    }

    /// Match one drawn line. `xl` holds the x of each boundary of `line` (`chars + 1` values).
    /// Returns the line's first plain char and the x of each plain-char boundary it covers, or
    /// `None` (cursor untouched) when the drawn text is not what the plain text says there.
    pub(in crate::view) fn line(&mut self, line: &str, xl: &[f32]) -> Option<(usize, Vec<f32>)> {
        let chars: Vec<char> = line.chars().collect();
        if chars.is_empty() || xl.len() != chars.len() + 1 {
            return None;
        }
        let mut at = self.cursor;
        while at < self.plain.len() {
            let ch = self.plain[at];
            let skip = if self.keep_indent {
                ch == '\n' || ch == '\r'
            } else {
                ch.is_whitespace()
            };
            if !skip {
                break;
            }
            at += 1;
        }
        let start = at;
        let mut edges = Vec::with_capacity(chars.len() + 1);
        for (i, &ch) in chars.iter().enumerate() {
            let here = self.plain.get(at).copied()?;
            if here == ch || (!self.keep_indent && ch.is_whitespace() && here.is_whitespace()) {
                edges.push(xl[i]);
                at += 1;
            } else {
                return None;
            }
            // A wrapped space stands for the whole run of spaces and tabs it replaced.
            if !self.keep_indent && ch.is_whitespace() {
                while self
                    .plain
                    .get(at)
                    .is_some_and(|c| c.is_whitespace() && *c != '\n' && *c != '\r')
                {
                    edges.push(xl[i]);
                    at += 1;
                }
            }
        }
        edges.push(*xl.last()?);
        self.cursor = at;
        Some((start, edges))
    }
}

/// Selection highlight colour: the link hue mixed into the chat
/// canvas (30 % light / 40 % dark).
pub(in crate::view) fn selection_fill() -> Color {
    mix(
        t().callout_note,
        t().chat_canvas,
        if t().dark { 40.0 } else { 30.0 },
    )
}

/// Boundaries of a plain text line drawn at one weight: `size`-px text starting at `left`.
pub(in crate::view) fn text_boundaries(
    line: &str,
    left: f32,
    width_of: impl Fn(&str) -> f32,
) -> Vec<f32> {
    let mut prefix = String::new();
    let mut out = Vec::with_capacity(line.chars().count() + 1);
    out.push(left);
    for ch in line.chars() {
        prefix.push(ch);
        out.push(left + width_of(&prefix));
    }
    out
}

/// Record a single-style text line (`line` is exactly the drawn text).
pub(in crate::view) fn record_text_line(
    aligner: &mut Aligner,
    item: usize,
    dy: f32,
    h: f32,
    dx: f32,
    line: &str,
    width_of: impl Fn(&str) -> f32,
) {
    if !enabled() {
        return;
    }
    let xl = text_boundaries(line, 0.0, width_of);
    if let Some((start, edges)) = aligner.line(line, &xl) {
        record(LineMeta {
            item,
            dy,
            h,
            dx,
            msg: 0,
            start,
            len: edges.len() - 1,
            edges,
        });
    }
}

/// A selected span inside an item: `(dy, h, x, w)`.
pub(in crate::view) type Highlight = (f32, f32, f32, f32);

/// Highlights of the lines of item `item`, from the state's selection.
pub(in crate::view) fn item_highlights(
    state: &State,
    metas: &[LineMeta],
    item: usize,
) -> Vec<Highlight> {
    highlights_by(metas, item, |meta| {
        state.selection_columns(meta.msg, meta.start, meta.len)
    })
}

/// Highlights of the lines of item `item`, with the selected columns of each line from `of`.
pub(in crate::view) fn highlights_by(
    metas: &[LineMeta],
    item: usize,
    of: impl Fn(&LineMeta) -> Option<(usize, usize)>,
) -> Vec<Highlight> {
    let mut out = Vec::new();
    for meta in metas.iter().filter(|meta| meta.item == item) {
        let Some((from, to)) = of(meta) else {
            continue;
        };
        let (Some(left), Some(right)) = (meta.edges.get(from), meta.edges.get(to)) else {
            continue;
        };
        out.push((meta.dy, meta.h, meta.dx + left, (right - left).max(1.0)));
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// Highlights of the lines of item `item` for chat find spans: `(start, len, active)` in the
/// message's plain text.
pub(in crate::view) fn find_highlights(
    metas: &[LineMeta],
    item: usize,
    spans: &[(usize, usize, bool)],
) -> Vec<(Highlight, bool)> {
    let mut out = Vec::new();
    for meta in metas.iter().filter(|meta| meta.item == item) {
        let line_start = meta.start;
        let line_end = meta.start + meta.len;
        for &(start, len, active) in spans {
            let range_end = start + len;
            let from = start.max(line_start);
            let to = range_end.min(line_end);
            if from >= to {
                continue;
            }
            let from_col = from - line_start;
            let to_col = to - line_start;
            let (Some(left), Some(right)) = (meta.edges.get(from_col), meta.edges.get(to_col))
            else {
                continue;
            };
            out.push((
                (meta.dy, meta.h, meta.dx + left, (right - left).max(1.0)),
                active,
            ));
        }
    }
    out.sort_by(|a, b| a.0.0.total_cmp(&b.0.0));
    out
}

/// Chat find highlight colour: #facc15 at 50% (active 60%).
pub(in crate::view) fn find_fill(active: bool) -> Color {
    if active {
        crate::view::brand::FIND_ACTIVE
    } else {
        crate::view::brand::FIND_MATCH
    }
}

/// `element` with `highlights` painted beneath it: the rects are flow children (laid out and
/// painted before the absolutely placed element).
pub(in crate::view) fn with_highlights(
    element: El,
    chat_w: f32,
    item_h: f32,
    highlights: &[Highlight],
) -> El {
    let fill = selection_fill();
    let colored: Vec<(Highlight, Color)> = highlights.iter().map(|&h| (h, fill)).collect();
    with_colored_highlights(element, chat_w, item_h, &colored)
}

fn highlight_layer(chat_w: f32, item_h: f32, highlights: &[(Highlight, Color)]) -> El {
    let mut layer = col()
        .size(Size::Fixed(chat_w), Size::Fixed(item_h))
        .gap(0.0)
        .align(Align::Start);
    let mut y = 0.0_f32;
    for &((dy, h, x, w), fill) in highlights {
        let gap = dy - y;
        if gap > 0.0 {
            layer = layer.child(row().size(Size::Fixed(chat_w), Size::Fixed(gap)));
        }
        layer = layer.child(
            row()
                .size(Size::Fixed(chat_w), Size::Fixed(h))
                .gap(0.0)
                .align(Align::Start)
                .child(row().size(Size::Fixed(x.max(0.0)), Size::Fixed(h)))
                .child(row().size(Size::Fixed(w), Size::Fixed(h)).fill(fill)),
        );
        y = dy.max(y) + h;
    }
    layer
}

/// Like [`with_highlights`] but each rect carries its own fill (selection and find layers).
pub(in crate::view) fn with_colored_highlights(
    element: El,
    chat_w: f32,
    item_h: f32,
    highlights: &[(Highlight, Color)],
) -> El {
    row()
        .size(Size::Fixed(chat_w), Size::Fixed(item_h))
        .align(Align::Start)
        .child(highlight_layer(chat_w, item_h, highlights))
        .child(
            row()
                .size(Size::Fixed(chat_w), Size::Fixed(item_h))
                .absolute(0.0, 0.0)
                .child(element),
        )
}

/// Find matches painted as a highlighter over the item (so message and code-block backgrounds do
/// not hide them); the translucent fill keeps the glyphs readable underneath.
pub(in crate::view) fn with_highlights_above(
    element: El,
    chat_w: f32,
    item_h: f32,
    highlights: &[(Highlight, Color)],
) -> El {
    row()
        .size(Size::Fixed(chat_w), Size::Fixed(item_h))
        .align(Align::Start)
        .child(
            row()
                .size(Size::Fixed(chat_w), Size::Fixed(item_h))
                .absolute(0.0, 0.0)
                .child(element),
        )
        .child(
            highlight_layer(chat_w, item_h, highlights)
                .absolute(0.0, 0.0)
                .layer(1),
        )
}

/// Window-space lines for the records of one message whose items start at `starts`.
pub(in crate::view) fn place(
    metas: &[LineMeta],
    starts: &[f32],
    origin: (f32, f32),
    scroll_top: f32,
    visible_end: f32,
) -> Vec<SelectableLine> {
    let mut out = Vec::new();
    for meta in metas {
        let Some(item_top) = starts.get(meta.item) else {
            continue;
        };
        let top = item_top + meta.dy;
        if top + meta.h <= scroll_top || top >= visible_end {
            continue;
        }
        out.push(SelectableLine {
            msg: meta.msg,
            start: meta.start,
            len: meta.len,
            top: origin.1 + top - scroll_top,
            bottom: origin.1 + top + meta.h - scroll_top,
            edges: meta
                .edges
                .iter()
                .map(|edge| origin.0 + meta.dx + edge)
                .collect(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligner_maps_wrapped_lines_back_to_plain_offsets() {
        let mut aligner = Aligner::new("one  two three\nfour", false);
        let (start, edges) = aligner
            .line("one two", &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0])
            .expect("first line");
        assert_eq!(start, 0);
        // The collapsed double space stays two plain chars: the second one is zero-width.
        assert_eq!(edges.len() - 1, 8);
        let (start, edges) = aligner
            .line("three", &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0])
            .expect("second line");
        assert_eq!((start, edges.len() - 1), (9, 5));
        let (start, _) = aligner.line("four", &[0.0; 5]).expect("after the newline");
        assert_eq!(start, 15);
        assert!(aligner.line("nope", &[0.0; 5]).is_none());
    }

    #[test]
    fn code_aligner_keeps_indentation() {
        let mut aligner = Aligner::new("fn a() {\n    b\n}", true);
        assert_eq!(aligner.line("fn a() {", &[0.0; 9]).map(|l| l.0), Some(0));
        assert_eq!(aligner.line("    b", &[0.0; 6]).map(|l| l.0), Some(9));
    }
}
