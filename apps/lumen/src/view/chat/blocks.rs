//! Markdown block builders (heading, paragraph, list, quote) and the block index that lets a long document be built one window at a time.

use crate::icons::{self, AppIcon};
use crate::markdown::{Block, ListItem};
use crate::view::chat::code_block::Owner;
use crate::view::chat::code_block::code_block_items;
use crate::view::chat::inline::{
    rich_line, rich_line_boundaries_weighted, rich_line_weighted, wrap_inline_to_width,
};
use crate::view::chat::metrics::{
    BLOCK_BORDER_INSET_PX, BLOCK_MARGIN_PX, BODY_LINE_HEIGHT_RATIO, CODE_MARGIN_PX, HEADING_H1_EM,
    HEADING_H2_EM, HEADING_H3_EM, HEADING_LINE_HEIGHT_RATIO, HEADING_MARGIN_PX,
    HEADING_WIDTH_RATIO, LANE_INSET_PX, LANE_MIN_W_PX, LIST_ITEM_GAP_PX, LIST_MARKER_GAP_PX,
    LIST_MARKER_W_PX, QUOTE_BAR_RADIUS_PX, QUOTE_BAR_W_PX, QUOTE_MARGIN_PX, QUOTE_PAD_Y_PX,
    QUOTE_TEXT_GAP_PX, QUOTE_TEXT_INSET_PX, QUOTE_VERTICAL_INSET_PX,
};
use crate::view::chat::select::{self, Aligner, LineMeta};
use crate::view::chat::table::table_items;
use crate::view::chat::window::{Column, Items, MemoKey, MemoKind, Span, memo};
use crate::view::prelude::*;
use crate::view::text::text_width;
use crate::view::theme::RADIUS_XXS;
use crate::view::theme::{ICON_XS, SPACE_2XS_PLUS};
use crate::view::theme::{edges, muted};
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
    /// Where the first of these blocks starts in the message's plain text.
    pub(in crate::view) plain_start: usize,
}

/// File preview document metrics (`markdown-preview.css`): 1.7 line height and 0.75em block
/// margins, instead of the chat transcript's compact 1.5 / 10 px.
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
            // A rendered diagram stands in for its fence in the preview of a file.
            if ctx.mermaid
                && super::mermaid_block::is_mermaid(lang)
                && let Some(items) = super::mermaid_block::mermaid_items(ctx, source, margin)
            {
                *block_seq += 1;
                let mut built = Items::default();
                for (h, element) in items {
                    built.add(h, element);
                }
                return built;
            }
            // `my-3` margins collapse with the previous block's trailing margin.
            let code = code_block_items(ctx, lang, source, *block_seq, margin, span);
            *block_seq += 1;
            code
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
        InChat::default(),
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
    // native-chat-markdown.css:15-25: h1 1.2857em, h2 1.1429em, h3 1.0714em; h4+ stay at
    // 1em. h1-h3 are `leading-tight` (1.25), h4+ keep the prose line height.
    let (size_em, tight) = match level {
        1 => (HEADING_H1_EM, true),
        2 => (HEADING_H2_EM, true),
        3 => (HEADING_H3_EM, true),
        _ => (1.0, false),
    };
    // File preview (`markdown-preview.css`): h1 1.85em, h2 1.4em, h3 1.15em on a 1.3 line,
    // snapped to the interface type scale (24 / 18 / 15 px at 13 px body).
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
    // NativeChatMarkdown.tsx:163 HEADING_SPACING `mt-5 mb-2.5 first:mt-0`: margins
    // collapse with the previous block's 10px bottom margin, so a heading adds 10px
    // on top of it (20px total) and nothing when it opens the message.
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

/// A GFM task item `[ ] text` / `[x] text`: whether it is done, and the text.
fn task_item(item: &str) -> Option<(bool, &str)> {
    let (done, rest) = if let Some(rest) = item.strip_prefix("[ ]") {
        (false, rest)
    } else {
        let rest = item
            .strip_prefix("[x]") // i18n-ignore
            .or_else(|| item.strip_prefix("[X]"))?; // i18n-ignore
        (true, rest)
    };
    let text = rest.strip_prefix(' ')?.trim_start();
    (!text.is_empty()).then_some((done, text))
}

/// The read-only checkbox standing in for a task item's list marker.
fn task_marker(done: bool, inset: f32, line_h: f32) -> El {
    const BOX: f32 = 13.0;
    let mut square = row()
        .size(Size::Fixed(BOX), Size::Fixed(BOX))
        .radius(RADIUS_XXS)
        .border(if done { t().primary } else { muted() }, 1.0)
        .center();
    if done {
        square = square.fill(t().primary).child(El::icon(
            icons::svg(AppIcon::Check),
            ICON_XS,
            t().primary_foreground,
        ));
    }
    row()
        .size(Size::Fixed(inset), Size::Fixed(line_h))
        .padding(edges(
            (inset - BOX - 6.0).max(0.0),
            ((line_h - BOX) / 2.0).round(),
            0.0,
            0.0,
        ))
        .child(square)
}

/// The wrapped lines of a whole list and, per line, its item and whether it opens it.
struct ListLines {
    lines: Lines,
    owners: Vec<(usize, bool)>,
    /// Lines of each item.
    counts: Vec<usize>,
}

/// Depth and number of each item: what a memo keys a list by, besides its texts.
fn list_shape(items: &[ListItem]) -> Vec<u64> {
    let mut shape = vec![4];
    shape.extend(items.iter().map(|item| {
        let number = item.number.map_or(0, |n| n as u64 + 1);
        number << 8 | u64::from(item.depth)
    }));
    shape
}

/// Left indent of an item: one marker cell per level, up to the depth that still leaves room.
fn list_indent(item: &ListItem, inset: f32) -> f32 {
    f32::from(item.depth.min(MAX_LIST_INDENT)) * inset
}

const MAX_LIST_INDENT: u8 = 6;

fn list_lines(ctx: &MarkdownCtx<'_>, bullets: &[ListItem], inset: f32) -> Rc<ListLines> {
    let soft = ctx.lane_w - inset;
    let hard = (ctx.chat_w - 4.0 - inset).max(ctx.lane_w - inset);
    let key = MemoKey::new(
        MemoKind::List,
        bullets.iter().map(|item| item.text.as_str()),
        &[
            u64::from(ctx.body_size.to_bits()),
            u64::from(soft.to_bits()),
            u64::from(hard.to_bits()),
            u64::from(inset.to_bits()),
        ]
        .into_iter()
        .chain(list_shape(bullets))
        .collect::<Vec<_>>(),
    );
    let cost = bullets.iter().map(|item| item.text.len() * 3 + 64).sum();
    memo(key, cost, || {
        let (mut lines, mut owners, mut counts) = (Vec::new(), Vec::new(), Vec::new());
        for (item_index, item) in bullets.iter().enumerate() {
            let text = task_item(&item.text).map_or(item.text.as_str(), |(_, text)| text);
            let indent = list_indent(item, inset);
            let wrapped = wrap_inline_to_width(
                text,
                ctx.body_size,
                (soft - indent).max(40.0),
                (hard - indent).max(40.0),
            );
            counts.push(wrapped.len());
            for (i, line) in wrapped.into_iter().enumerate() {
                owners.push((item_index, i == 0));
                lines.push(line);
            }
        }
        ListLines {
            lines: Lines::new(lines),
            owners,
            counts,
        }
    })
}

/// Bulleted and numbered lists: a marker cell, `gap-2`, then the wrapped item text; a nested
/// list starts under the text of its parent.
fn list_items(ctx: &MarkdownCtx<'_>, bullets: &[ListItem], span: Span) -> Items {
    let markers: Vec<String> = bullets
        .iter()
        .map(|item| {
            item.number
                .map_or_else(|| "•".to_owned(), |number| format!("{number}."))
        })
        .collect();
    let marker_w = bullets
        .iter()
        .zip(&markers)
        .filter(|(item, _)| item.number.is_some())
        .map(|(_, marker)| text_width(marker, ctx.body_size, false).ceil())
        .fold(LIST_MARKER_W_PX, f32::max);
    let inset = marker_w + LIST_MARKER_GAP_PX;
    let (body_size, body_color, line_h) = (ctx.body_size, ctx.body_color, ctx.line_h);
    let list = list_lines(ctx, bullets, inset);
    let plain = || {
        bullets
            .iter()
            .map(|item| crate::markdown::inline_plain(&item.text))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut items = Column::new(span);
    let mut n = 0usize;
    for (item_index, &count) in list.counts.iter().enumerate() {
        for _ in 0..count {
            let (Some(line), Some(&(_, first))) = (list.lines.lines.get(n), list.owners.get(n))
            else {
                break;
            };
            let at = items.len();
            let indent = bullets
                .get(item_index)
                .map_or(0.0, |item| list_indent(item, inset));
            items.push(line_h, |_| {
                list.lines.record(
                    n,
                    plain,
                    (at, 0.0, line_h, indent + inset),
                    body_size,
                    false,
                );
                let task = bullets
                    .get(item_index)
                    .and_then(|item| task_item(&item.text));
                let bullet = if first {
                    markers.get(item_index).map_or(" ", String::as_str)
                } else {
                    " "
                };
                // `list-disc` / `list-decimal` outside the `ms-5` item box: the disc is 4px,
                // centred 13px left of the text; a number ends 3px before it.
                let marker = if let Some((done, _)) = task.filter(|_| first) {
                    task_marker(done, inset, line_h)
                } else if bullet == "•" && task.is_none() {
                    row()
                        .size(Size::Fixed(inset), Size::Fixed(line_h))
                        .padding(edges(
                            inset - 13.0 - 2.0,
                            line_h / 2.0 - 2.0 + 0.5,
                            0.0,
                            0.0,
                        ))
                        .child(
                            row()
                                .size(Size::Fixed(4.0), Size::Fixed(4.0))
                                .radius(RADIUS_XXS)
                                .fill(body_color),
                        )
                } else {
                    let w = text_width(bullet, body_size, false).ceil() + 1.0;
                    row()
                        .size(Size::Fixed(inset), Size::Fixed(line_h))
                        .justify(Justify::End)
                        .padding(edges(0.0, 0.0, SPACE_2XS_PLUS, 0.0))
                        .child(
                            El::text(bullet, body_size, body_color)
                                .size(Size::Fixed(w), Size::Fixed(line_h)),
                        )
                };
                row()
                    .size(Size::Grow(1.0), Size::Fixed(line_h))
                    .gap(0.0)
                    .align(Align::Start)
                    .child(row().size(Size::Fixed(indent), Size::Fixed(line_h)))
                    .child(marker)
                    .child(rich_line(
                        line,
                        body_size,
                        body_color,
                        ctx.chat_w - indent - inset,
                    ))
            });
            n += 1;
        }
        if item_index + 1 < bullets.len() {
            // `space-y-0.75` between items (NativeChatMarkdown.tsx:190).
            items.push(LIST_ITEM_GAP_PX, |_| blank(LIST_ITEM_GAP_PX));
        }
    }
    let margin = ctx.block_margin();
    items.push(margin, |_| blank(margin));
    items.finish()
}

fn quote_items(ctx: &MarkdownCtx<'_>, quote: &str, prev_margin: f32, span: Span) -> Items {
    let (body_size, line_h) = (ctx.body_size, ctx.line_h);
    // `my-3 border-s-2 border-border/70 ps-3` (comment-markdown-element-renderers.tsx:321): the
    // text sits 14px right of the block edge and the margins are 12px.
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
