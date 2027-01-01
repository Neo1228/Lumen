//! Markdown block builders (heading, paragraph, list, quote) and the block index that lets a long document be built one window at a time.

mod list;

use list::{list_items, list_shape};

use crate::markdown::Block;
use crate::view::chat::code_block::Owner;
use crate::view::chat::code_block::code_block_items;
use crate::view::chat::inline::{
    rich_line, rich_line_boundaries_weighted, rich_line_weighted, wrap_inline_to_width,
};
use crate::view::chat::mermaid_block::Drawn;
use crate::view::chat::metrics::{
    BLOCK_BORDER_INSET_PX, BLOCK_MARGIN_PX, BODY_LINE_HEIGHT_RATIO, CODE_MARGIN_PX, HEADING_H1_EM,
    HEADING_H2_EM, HEADING_H3_EM, HEADING_LINE_HEIGHT_RATIO, HEADING_MARGIN_PX,
    HEADING_WIDTH_RATIO, LANE_INSET_PX, LANE_MIN_W_PX, QUOTE_BAR_RADIUS_PX, QUOTE_BAR_W_PX,
    QUOTE_MARGIN_PX, QUOTE_PAD_Y_PX, QUOTE_TEXT_GAP_PX, QUOTE_TEXT_INSET_PX,
    QUOTE_VERTICAL_INSET_PX,
};
use crate::view::chat::select::{self, Aligner, LineMeta};
use crate::view::chat::table::table_items;
use crate::view::chat::window::{Column, Items, MemoKey, MemoKind, Span, memo};
use crate::view::prelude::*;
use crate::view::theme::muted;
use crate::view::widgets::blank;
use std::cell::{Cell, OnceCell};
use std::rc::Rc;

/// Inputs every markdown block builder shares.
pub(super) struct MarkdownCtx<'a> {
    pub(super) state: &'a State,
    pub(super) chat_w: f32,
    pub(super) body_size: f32,
    pub(super) body_color: Color,
    pub(super) lane_w: f32,
    pub(super) line_h: f32,
    /// Draw Mermaid fences as rendered diagrams (the Markdown preview of a file).
    pub(super) mermaid: bool,
    /// Draw Mermaid fences: a finished answer or a document, not one still streaming.
    pub(super) diagrams: bool,
    /// The chat message these blocks are of.
    pub(super) owner: Option<Owner>,
    /// Where the active find match is in the block being built, when it is in this one.
    pub(super) focus: Cell<Option<usize>>,
}

fn markdown_ctx<'a>(
    state: &'a State,
    blocks_w: f32,
    body_size: f32,
    body_color: Color,
    mermaid: bool,
) -> MarkdownCtx<'a> {
    MarkdownCtx {
        state,
        chat_w: blocks_w,
        body_size,
        body_color,
        lane_w: (blocks_w - LANE_INSET_PX).max(LANE_MIN_W_PX),
        line_h: if mermaid {
            (body_size * DOC_LINE_HEIGHT_RATIO * 2.0).round() / 2.0
        } else {
            (body_size * BODY_LINE_HEIGHT_RATIO).ceil()
        },
        mermaid,
        diagrams: mermaid,
        owner: None,
        focus: Cell::new(None),
    }
}

/// What a chat message adds to its markdown: which message it is, and where in its plain text
/// the active find match is.
#[derive(Clone, Copy, Default)]
pub(in crate::view) struct InChat {
    pub(in crate::view) owner: Option<Owner>,
    pub(in crate::view) focus: Option<usize>,
    /// Fenced blocks of the message before these ones.
    pub(in crate::view) first_code: usize,
    /// Draw Mermaid fences (a finished answer).
    pub(in crate::view) diagrams: bool,
    /// Where the first of these blocks starts in the message's plain text.
    pub(in crate::view) plain_start: usize,
}

/// File preview metrics: 1.7 line height and 0.75em block margins for reading a document, instead
/// of the chat transcript's compact 1.5 / 10 px.
pub(super) const DOC_LINE_HEIGHT_RATIO: f32 = 1.7;
pub(super) const DOC_BLOCK_MARGIN_EM: f32 = 0.75;
pub(super) const DOC_HEADING_MARGIN_TOP_EM: f32 = 1.5;
pub(super) const DOC_HEADING_MARGIN_BOTTOM_EM: f32 = 0.5;

/// Round a document metric to the half-pixel layout grid.
fn snap_half(value: f32) -> f32 {
    (value * 2.0).round() / 2.0
}

impl MarkdownCtx<'_> {
    /// Trailing margin of a markdown block or block-like element.
    pub(super) fn block_margin(&self) -> f32 {
        if self.mermaid {
            (self.body_size * DOC_BLOCK_MARGIN_EM * 2.0).round() / 2.0
        } else {
            BLOCK_MARGIN_PX
        }
    }

    /// Top/bottom margin of a code, table, quote or diagram block.
    pub(super) fn wide_margin(&self) -> f32 {
        if self.mermaid {
            self.block_margin()
        } else {
            CODE_MARGIN_PX
        }
    }
}

/// Items of one block. `prev_margin` is the height of the last item before it (`None` at the
/// top of the document); `block_seq` counts the fenced blocks seen so far; only what `span`
/// (block coordinates) touches is built.
fn block_items(
    ctx: &MarkdownCtx<'_>,
    block: &Block,
    block_index: usize,
    block_seq: &mut usize,
    prev_margin: Option<f32>,
    span: Span,
) -> Items {
    let margin = prev_margin.unwrap_or(0.0);
    match block {
        Block::Heading {
            level,
            text: heading,
        } => heading_items(ctx, *level, heading, prev_margin, span),
        Block::Paragraph(paragraph) => paragraph_items(ctx, paragraph, span),
        Block::List(list) => list_items(ctx, list, span),
        Block::Quote(quote) => quote_items(ctx, quote, margin, span),
        Block::Table { headers, rows } => {
            table_items(ctx, headers, rows, block_index, margin, span)
        }
        Block::Code { lang, source } => {
            let mut built = Items::default();
            if ctx.diagrams && super::mermaid_block::is_mermaid(lang) {
                match super::mermaid_block::mermaid_items(ctx, source, margin) {
                    // A drawn diagram stands in for its fence.
                    Drawn::Picture(items) => {
                        *block_seq += 1;
                        for (h, element) in items {
                            built.add(h, element);
                        }
                        return built;
                    }
                    Drawn::Failed(line) => {
                        let (h, element) = *line;
                        built.add(h, element);
                    }
                    Drawn::Pending => {}
                }
            }
            // The margins collapse with the previous block's trailing margin.
            built.append(code_block_items(
                ctx, lang, source, *block_seq, margin, span,
            ));
            *block_seq += 1;
            built
        }
    }
}

pub(in crate::view) fn build_markdown_items(
    state: &State,
    blocks: &[Block],
    chat_w: f32,
    body_size: f32,
    body_color: Color,
) -> Vec<(f32, El)> {
    build_markdown_items_in(
        state,
        blocks,
        chat_w,
        body_size,
        body_color,
        InChat {
            diagrams: true,
            ..InChat::default()
        },
        Span::ALL,
    )
    .into_pairs()
}

/// [`build_markdown_items`] for a part of a message: `chat` says which, and only what `span`
/// touches is built.
pub(in crate::view) fn build_markdown_items_in(
    state: &State,
    blocks: &[Block],
    chat_w: f32,
    body_size: f32,
    body_color: Color,
    chat: InChat,
    span: Span,
) -> Items {
    let mut ctx = markdown_ctx(state, chat_w, body_size, body_color, false);
    ctx.owner = chat.owner;
    ctx.diagrams = chat.diagrams;
    let mut column = Column::new(span);
    let mut block_seq = chat.first_code;
    let mut start = chat.plain_start;
    for (block_index, block) in blocks.iter().enumerate() {
        let mark = select::mark();
        if let Some(focus) = chat.focus {
            let inside = focus
                .checked_sub(start)
                .filter(|offset| *offset < plain_len(block));
            ctx.focus.set(inside);
        }
        let built = block_items(
            &ctx,
            block,
            block_index,
            &mut block_seq,
            column.last_height(),
            column.rest(),
        );
        if select::enabled() {
            select::shift(mark, column.len(), start);
        }
        if select::enabled() || chat.focus.is_some() {
            start += plain_len(block) + 2;
        }
        column.append(built);
    }
    column.finish()
}

/// The text of a block, piece by piece, and its shape: what a memo of the block is keyed by.
fn block_key(kind: MemoKind, block: &Block) -> MemoKey {
    match block {
        Block::Heading { text, .. } => MemoKey::new(kind, [text.as_str()], &[1]),
        Block::Paragraph(text) => MemoKey::new(kind, [text.as_str()], &[2]),
        Block::Quote(text) => MemoKey::new(kind, [text.as_str()], &[3]),
        Block::List(items) => MemoKey::new(
            kind,
            items.iter().map(|item| item.text.as_str()),
            &list_shape(items),
        ),
        Block::Table { headers, rows } => {
            let mut shape = vec![6, headers.len() as u64];
            shape.extend(rows.iter().map(|row| row.len() as u64));
            MemoKey::new(
                kind,
                headers
                    .iter()
                    .chain(rows.iter().flatten())
                    .map(String::as_str),
                &shape,
            )
        }
        Block::Code { source, .. } => MemoKey::new(kind, [source.as_str()], &[7]),
    }
}

/// Chars of a block in the message's plain text.
pub(in crate::view) fn plain_len(block: &Block) -> usize {
    *memo(block_key(MemoKind::PlainLen, block), 64, || {
        crate::markdown::block_plain(block).chars().count()
    })
}

/// The wrapped lines of one block's text and, once one is drawn, where each line starts in the
/// block's plain text.
pub(super) struct Lines {
    pub(super) lines: Vec<String>,
    marks: OnceCell<Marks>,
}

struct Marks {
    plain: Rc<[char]>,
    /// The aligner's cursor before each line.
    cursors: Vec<usize>,
}

impl Lines {
    pub(super) fn new(lines: Vec<String>) -> Self {
        Self {
            lines,
            marks: OnceCell::new(),
        }
    }

    /// Report line `n` (as `rich_line` draws it) for selection. `plain` is the block's plain
    /// text; `at` is `(item, dy, height, dx)`.
    pub(super) fn record(
        &self,
        n: usize,
        plain: impl FnOnce() -> String,
        (item, dy, h, dx): (usize, f32, f32, f32),
        size: f32,
        bold: bool,
    ) {
        if !select::enabled() {
            return;
        }
        let marks = self.marks.get_or_init(|| {
            let plain: Rc<[char]> = plain().chars().collect();
            let mut aligner = Aligner::resume(Rc::clone(&plain), false, 0);
            let cursors = self
                .lines
                .iter()
                .map(|line| {
                    let before = aligner.cursor();
                    let drawn = crate::markdown::inline_plain(line);
                    let edges = vec![0.0; drawn.chars().count() + 1];
                    let _ = aligner.line(&drawn, &edges);
                    before
                })
                .collect();
            Marks { plain, cursors }
        });
        let (Some(line), Some(&cursor)) = (self.lines.get(n), marks.cursors.get(n)) else {
            return;
        };
        let (drawn, xl) = rich_line_boundaries_weighted(line, size, bold);
        let mut aligner = Aligner::resume(Rc::clone(&marks.plain), false, cursor);
        if let Some((start, edges)) = aligner.line(&drawn, &xl) {
            select::record(LineMeta {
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
}

/// `wrap_inline_to_width`, memoised by the text and the widths.
pub(super) fn wrapped(text: &str, size: f32, width: f32, hard_w: f32) -> Rc<Lines> {
    let key = MemoKey::new(
        MemoKind::Wrapped,
        [text],
        &[
            u64::from(size.to_bits()),
            u64::from(width.to_bits()),
            u64::from(hard_w.to_bits()),
        ],
    );
    memo(key, text.len() * 3 + 64, || {
        Lines::new(wrap_inline_to_width(text, size, width, hard_w))
    })
}

/// The memoised lines of [`wrapped_plain`].
#[derive(Default)]
pub(super) struct PlainLines(Vec<String>);

impl std::ops::Deref for PlainLines {
    type Target = [String];

    fn deref(&self) -> &[String] {
        &self.0
    }
}

/// `wrap_to_width` (plain text, one weight), memoised.
pub(super) fn wrapped_plain(text: &str, size: f32, width: f32) -> Rc<PlainLines> {
    let key = MemoKey::new(
        MemoKind::Lines,
        [text],
        &[u64::from(size.to_bits()), u64::from(width.to_bits())],
    );
    memo(key, text.len() * 3 + 64, || {
        PlainLines(crate::view::text::wrap_to_width(text, size, width, false))
    })
}

/// Heights of a whole document laid out once, so a long one can be drawn a window at a time:
/// the top of every block, plus what the next block's builder needs from the ones before it.
pub(in crate::view) struct MarkdownIndex {
    /// `blocks.len() + 1` offsets; the last is the content height.
    tops: Vec<f32>,
    /// Height of the last item at the end of each block (margin collapsing input).
    tails: Vec<Option<f32>>,
    /// Fenced blocks before each block (the `seq` of `code_block_items`).
    seqs: Vec<usize>,
}

impl MarkdownIndex {
    pub(in crate::view) fn total_height(&self) -> f32 {
        self.tops.last().copied().unwrap_or(0.0)
    }

    /// Blocks overlapping `[top, bottom)` (at least the one containing `top` when any exist).
    pub(in crate::view) fn blocks_in(&self, top: f32, bottom: f32) -> std::ops::Range<usize> {
        let count = self.tails.len();
        let first = self
            .tops
            .partition_point(|edge| *edge <= top)
            .saturating_sub(1);
        let first = first.min(count);
        let end = self.tops.partition_point(|edge| *edge < bottom).min(count);
        first..end.max(first)
    }
}

/// Lay the blocks out once (tops and trailing margins). `mermaid` draws Mermaid fences as
/// rendered diagrams (the Markdown preview of a file).
pub(in crate::view) fn index_markdown_with(
    state: &State,
    blocks: &[Block],
    chat_w: f32,
    body_size: f32,
    body_color: Color,
    mermaid: bool,
) -> MarkdownIndex {
    let ctx = markdown_ctx(state, chat_w, body_size, body_color, mermaid);
    let mut index = MarkdownIndex {
        tops: Vec::with_capacity(blocks.len() + 1),
        tails: Vec::with_capacity(blocks.len()),
        seqs: Vec::with_capacity(blocks.len()),
    };
    let (mut y, mut seq, mut tail) = (0.0_f32, 0usize, None);
    for (block_index, block) in blocks.iter().enumerate() {
        index.tops.push(y);
        index.seqs.push(seq);
        let items = block_items(&ctx, block, block_index, &mut seq, tail, Span::NONE);
        y += items.height();
        tail = items.last_height().or(tail);
        index.tails.push(tail);
    }
    index.tops.push(y);
    index
}

/// Items of `range` with the top of each block, built exactly as the whole-document pass did.
#[allow(
    clippy::too_many_arguments,
    reason = "mirrors build_markdown_window plus one flag"
)]
pub(in crate::view) fn build_markdown_window_with(
    state: &State,
    blocks: &[Block],
    index: &MarkdownIndex,
    range: std::ops::Range<usize>,
    chat_w: f32,
    body_size: f32,
    body_color: Color,
    mermaid: bool,
) -> Vec<(f32, Vec<(f32, El)>)> {
    let ctx = markdown_ctx(state, chat_w, body_size, body_color, mermaid);
    let mut out = Vec::with_capacity(range.len());
    for block_index in range {
        let Some(block) = blocks.get(block_index) else {
            break;
        };
        let mut seq = index.seqs.get(block_index).copied().unwrap_or(0);
        let tail = block_index
            .checked_sub(1)
            .and_then(|before| index.tails.get(before).copied().flatten());
        let items = block_items(&ctx, block, block_index, &mut seq, tail, Span::ALL);
        out.push((
            index.tops.get(block_index).copied().unwrap_or(0.0),
            items.into_pairs(),
        ));
    }
    out
}

fn heading_items(
    ctx: &MarkdownCtx<'_>,
    level: u8,
    heading: &str,
    prev_margin: Option<f32>,
    span: Span,
) -> Items {
    let (body_size, body_color) = (ctx.body_size, ctx.body_color);
    // h1 1.2857em, h2 1.1429em, h3 1.0714em (18 / 16 / 15 px at 14 px); h4+ stay at 1em. h1-h3 sit
    // on a tight 1.25 line, h4+ keep the prose line height.
    let (size_em, tight) = match level {
        1 => (HEADING_H1_EM, true),
        2 => (HEADING_H2_EM, true),
        3 => (HEADING_H3_EM, true),
        _ => (1.0, false),
    };
    // File preview: h1 1.85em, h2 1.4em, h3 1.15em on a 1.3 line, snapped to the interface type
    // scale (24 / 18 / 15 px at 13 px body).
    let (heading_size, heading_h) = if ctx.mermaid {
        let size = match level {
            1 => 24.0,
            2 => 18.0,
            3 => 15.0,
            _ => body_size,
        };
        (size, (size * 1.3_f32).ceil())
    } else {
        let size = body_size * size_em;
        let height = if tight {
            (size * HEADING_LINE_HEIGHT_RATIO).round()
        } else {
            ctx.line_h
        };
        (size, height)
    };
    let lines = wrapped(
        heading,
        heading_size,
        ctx.lane_w * HEADING_WIDTH_RATIO,
        (ctx.chat_w - BLOCK_BORDER_INSET_PX).max(ctx.lane_w * HEADING_WIDTH_RATIO),
    );
    let mut items = Column::new(span);
    // Margins collapse with the previous block's 10px bottom margin, so a heading adds 10px on top
    // of it (20px total) and nothing when it opens the message.
    if ctx.mermaid {
        let top = snap_half(heading_size * DOC_HEADING_MARGIN_TOP_EM);
        if let Some(previous) = prev_margin {
            let extra = snap_half((top - previous).max(0.0));
            if extra > 0.0 {
                items.push(extra, |_| blank(extra));
            }
        }
    } else if prev_margin.is_some() {
        items.push(HEADING_MARGIN_PX, |_| blank(HEADING_MARGIN_PX));
    }
    for (n, line) in lines.lines.iter().enumerate() {
        let item = items.len();
        items.push(heading_h, |_| {
            lines.record(
                n,
                || crate::markdown::inline_plain(heading),
                (item, 0.0, heading_h, 0.0),
                heading_size,
                true,
            );
            row()
                .size(Size::Grow(1.0), Size::Fixed(heading_h))
                .align(Align::Center)
                .child(rich_line_weighted(
                    line,
                    heading_size,
                    body_color,
                    ctx.chat_w,
                    true,
                ))
        });
    }
    let bottom = if ctx.mermaid {
        snap_half(heading_size * DOC_HEADING_MARGIN_BOTTOM_EM)
    } else {
        BLOCK_MARGIN_PX
    };
    items.push(bottom, |_| blank(bottom));
    items.finish()
}

fn paragraph_items(ctx: &MarkdownCtx<'_>, paragraph: &str, span: Span) -> Items {
    let lines = wrapped(
        paragraph,
        ctx.body_size,
        ctx.lane_w,
        (ctx.chat_w - BLOCK_BORDER_INSET_PX).max(ctx.lane_w),
    );
    let mut items = Column::new(span);
    for (n, line) in lines.lines.iter().enumerate() {
        items.push(ctx.line_h, |_| {
            lines.record(
                n,
                || crate::markdown::inline_plain(paragraph),
                (n, 0.0, ctx.line_h, 0.0),
                ctx.body_size,
                false,
            );
            rich_line(line, ctx.body_size, ctx.body_color, ctx.chat_w)
        });
    }
    let margin = ctx.block_margin();
    items.push(margin, |_| blank(margin));
    items.finish()
}

fn quote_items(ctx: &MarkdownCtx<'_>, quote: &str, prev_margin: f32, span: Span) -> Items {
    let (body_size, line_h) = (ctx.body_size, ctx.line_h);
    // A 2px rule and a 12px gap: the text sits 14px right of the block edge and the margins are
    // 12px.
    let text_w = (ctx.lane_w - QUOTE_TEXT_INSET_PX).max(40.0);
    let lines = wrapped(
        quote,
        body_size,
        text_w,
        (ctx.chat_w - QUOTE_TEXT_INSET_PX).max(text_w),
    );
    let quote_margin = if ctx.mermaid {
        ctx.block_margin()
    } else {
        QUOTE_MARGIN_PX
    };
    let quote_h = lines.lines.len() as f32 * line_h + QUOTE_VERTICAL_INSET_PX;
    let top_up = (quote_margin - prev_margin).max(0.0);
    let mut items = Column::new(span);
    if top_up > 0.0 {
        items.push(top_up, |_| blank(top_up));
    }
    let quote_item = items.len();
    items.push(quote_h, |seen| {
        let count = lines.lines.len();
        let shown = seen.rows(QUOTE_PAD_Y_PX, line_h, count);
        let mut body_col = col()
            .size(
                Size::Grow(1.0),
                Size::Fixed(quote_h - QUOTE_VERTICAL_INSET_PX),
            )
            .gap(0.0);
        // The height `rich_line` gives a row; the spacers keep the rows out of view in place.
        let row_h = (body_size * BODY_LINE_HEIGHT_RATIO).ceil();
        if shown.start > 0 {
            body_col = body_col.child(blank(shown.start as f32 * row_h));
        }
        for n in shown.clone() {
            let Some(line) = lines.lines.get(n) else {
                break;
            };
            lines.record(
                n,
                || crate::markdown::inline_plain(quote),
                (
                    quote_item,
                    QUOTE_PAD_Y_PX + n as f32 * line_h,
                    line_h,
                    QUOTE_TEXT_INSET_PX,
                ),
                body_size,
                false,
            );
            body_col = body_col.child(rich_line(
                line,
                body_size,
                muted(),
                ctx.chat_w - QUOTE_TEXT_INSET_PX,
            ));
        }
        if shown.end < count {
            body_col = body_col.child(blank((count - shown.end) as f32 * row_h));
        }
        let border = t().border;
        // Lines that are not built are not there to read: the quote says all of itself.
        if shown.len() < count {
            body_col = body_col.label(crate::markdown::inline_plain(quote));
        }
        row()
            .size(Size::Fixed(ctx.chat_w), Size::Fixed(quote_h))
            .align(Align::Start)
            .gap(QUOTE_TEXT_GAP_PX)
            .padding(Edges::xy(0.0, QUOTE_PAD_Y_PX))
            .child(
                row()
                    .size(
                        Size::Fixed(QUOTE_BAR_W_PX),
                        Size::Fixed(quote_h - QUOTE_VERTICAL_INSET_PX),
                    )
                    .fill(crate::view::theme::wash(
                        border,
                        (f32::from(border.a) * 0.7) as u8,
                    ))
                    .radius(QUOTE_BAR_RADIUS_PX),
            )
            .child(body_col)
    });
    items.push(quote_margin, |_| blank(quote_margin));
    items.finish()
}
