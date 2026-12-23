//! Markdown block builders (heading, paragraph, list, quote) and the block index that lets a long document be built one window at a time.

use crate::icons::{self, AppIcon};
use crate::markdown::Block;
use crate::view::chat::code_block::code_block_items;
use crate::view::chat::inline::{
    rich_line, rich_line_boundaries, rich_line_boundaries_weighted, rich_line_weighted,
    wrap_inline_to_width,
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
use crate::view::prelude::*;
use crate::view::text::text_width;
use crate::view::theme::RADIUS_XXS;
use crate::view::theme::{edges, muted};
use crate::view::widgets::blank;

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
    }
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
/// top of the document); `block_seq` counts the fenced blocks seen so far.
fn block_items(
    ctx: &MarkdownCtx<'_>,
    block: &Block,
    block_index: usize,
    block_seq: &mut usize,
    prev_margin: Option<f32>,
) -> Vec<(f32, El)> {
    let margin = prev_margin.unwrap_or(0.0);
    match block {
        Block::Heading {
            level,
            text: heading,
        } => heading_items(ctx, *level, heading, prev_margin),
        Block::Paragraph(paragraph) => paragraph_items(ctx, paragraph),
        Block::Bullets(bullets) => {
            let markers = vec!["•"; bullets.len()];
            list_items(ctx, bullets, &markers, LIST_MARKER_W_PX)
        }
        Block::Ordered { start, items: list } => {
            let markers: Vec<String> = (0..list.len()).map(|n| format!("{}.", start + n)).collect();
            let marker_w = markers
                .iter()
                .map(|marker| text_width(marker, ctx.body_size, false).ceil())
                .fold(LIST_MARKER_W_PX, f32::max);
            list_items(ctx, list, &markers, marker_w)
        }
        Block::Quote(quote) => quote_items(ctx, quote, margin),
        Block::Table { headers, rows } => table_items(ctx, headers, rows, block_index, margin),
        Block::Code { lang, source } => {
            // A rendered diagram stands in for its fence in the preview of a file.
            if ctx.mermaid
                && super::mermaid_block::is_mermaid(lang)
                && let Some(items) = super::mermaid_block::mermaid_items(ctx, source, margin)
            {
                *block_seq += 1;
                return items;
            }
            // `my-3` margins collapse with the previous block's trailing margin.
            let code = code_block_items(ctx, lang, source, *block_seq, margin);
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
    let ctx = markdown_ctx(state, chat_w, body_size, body_color, false);
    let mut items: Vec<(f32, El)> = Vec::new();
    let mut block_seq = 0usize;
    let starts = if select::enabled() {
        crate::markdown::plain_message(blocks).1
    } else {
        Vec::new()
    };
    for (block_index, block) in blocks.iter().enumerate() {
        let mark = select::mark();
        let prev_margin = items.last().map(|item| item.0);
        let block_items = block_items(&ctx, block, block_index, &mut block_seq, prev_margin);
        select::shift(
            mark,
            items.len(),
            starts.get(block_index).copied().unwrap_or(0),
        );
        items.extend(block_items);
    }
    items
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
        let items = block_items(&ctx, block, block_index, &mut seq, tail);
        y += items.iter().map(|item| item.0).sum::<f32>();
        tail = items.last().map(|item| item.0).or(tail);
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
        let items = block_items(&ctx, block, block_index, &mut seq, tail);
        out.push((index.tops.get(block_index).copied().unwrap_or(0.0), items));
    }
    out
}

/// Record a `rich_line`-drawn line (inline markers resolved per line, chips and weights).
fn record_rich(
    aligner: &mut Aligner,
    (item, dy, h, dx): (usize, f32, f32, f32),
    line: &str,
    size: f32,
) {
    if !select::enabled() {
        return;
    }
    let (plain, xl) = rich_line_boundaries(line, size);
    if let Some((start, edges)) = aligner.line(&plain, &xl) {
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

fn heading_items(
    ctx: &MarkdownCtx<'_>,
    level: u8,
    heading: &str,
    prev_margin: Option<f32>,
) -> Vec<(f32, El)> {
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
    let lines = wrap_inline_to_width(
        heading,
        heading_size,
        ctx.lane_w * HEADING_WIDTH_RATIO,
        (ctx.chat_w - BLOCK_BORDER_INSET_PX).max(ctx.lane_w * HEADING_WIDTH_RATIO),
    );
    let mut items = Vec::new();
    // NativeChatMarkdown.tsx:163 HEADING_SPACING `mt-5 mb-2.5 first:mt-0`: margins
    // collapse with the previous block's 10px bottom margin, so a heading adds 10px
    // on top of it (20px total) and nothing when it opens the message.
    if ctx.mermaid {
        let top = snap_half(heading_size * DOC_HEADING_MARGIN_TOP_EM);
        if let Some(previous) = prev_margin {
            let extra = snap_half((top - previous).max(0.0));
            if extra > 0.0 {
                items.push((extra, blank(extra)));
            }
        }
    } else if prev_margin.is_some() {
        items.push((HEADING_MARGIN_PX, blank(HEADING_MARGIN_PX)));
    }
    let mut aligner = Aligner::new(&crate::markdown::inline_plain(heading), false);
    for line in lines {
        if select::enabled() {
            let (plain, xl) = rich_line_boundaries_weighted(&line, heading_size, true);
            if let Some((start, edges)) = aligner.line(&plain, &xl) {
                select::record(LineMeta {
                    item: items.len(),
                    dy: 0.0,
                    h: heading_h,
                    dx: 0.0,
                    msg: 0,
                    start,
                    len: edges.len() - 1,
                    edges,
                });
            }
        }
        items.push((
            heading_h,
            row()
                .size(Size::Grow(1.0), Size::Fixed(heading_h))
                .align(Align::Center)
                .child(rich_line_weighted(
                    &line,
                    heading_size,
                    body_color,
                    ctx.chat_w,
                    true,
                )),
        ));
    }
    let bottom = if ctx.mermaid {
        snap_half(heading_size * DOC_HEADING_MARGIN_BOTTOM_EM)
    } else {
        BLOCK_MARGIN_PX
    };
    items.push((bottom, blank(bottom)));
    items
}

fn paragraph_items(ctx: &MarkdownCtx<'_>, paragraph: &str) -> Vec<(f32, El)> {
    let lines = wrap_inline_to_width(
        paragraph,
        ctx.body_size,
        ctx.lane_w,
        (ctx.chat_w - BLOCK_BORDER_INSET_PX).max(ctx.lane_w),
    );
    let mut items = Vec::with_capacity(lines.len() + 1);
    let mut aligner = Aligner::new(&crate::markdown::inline_plain(paragraph), false);
    for line in lines {
        record_rich(
            &mut aligner,
            (items.len(), 0.0, ctx.line_h, 0.0),
            &line,
            ctx.body_size,
        );
        items.push((
            ctx.line_h,
            rich_line(&line, ctx.body_size, ctx.body_color, ctx.chat_w),
        ));
    }
    let margin = ctx.block_margin();
    items.push((margin, blank(margin)));
    items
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
            10.0,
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

/// Bulleted and numbered lists: a `marker_w` marker cell, `gap-2`, then the wrapped item text.
fn list_items<M: AsRef<str>>(
    ctx: &MarkdownCtx<'_>,
    bullets: &[String],
    markers: &[M],
    marker_w: f32,
) -> Vec<(f32, El)> {
    let inset = marker_w + LIST_MARKER_GAP_PX;
    let (body_size, body_color, line_h) = (ctx.body_size, ctx.body_color, ctx.line_h);
    let mut items = Vec::new();
    let mut aligner = Aligner::new(
        &bullets
            .iter()
            .map(|item| crate::markdown::inline_plain(item))
            .collect::<Vec<_>>()
            .join("\n"),
        false,
    );
    for (item_index, item) in bullets.iter().enumerate() {
        let task = task_item(item);
        let lines = wrap_inline_to_width(
            task.map_or(item.as_str(), |(_, text)| text),
            body_size,
            ctx.lane_w - inset,
            (ctx.chat_w - 4.0 - inset).max(ctx.lane_w - inset),
        );
        for (i, line) in lines.into_iter().enumerate() {
            let bullet = if i == 0 {
                markers[item_index].as_ref()
            } else {
                " "
            };
            record_rich(
                &mut aligner,
                (items.len(), 0.0, line_h, inset),
                &line,
                body_size,
            );
            // `list-disc` / `list-decimal` outside the `ms-5` item box: the disc is 4px, centred 13px
            // left of the text; a number ends 3px before it.
            let marker = if let Some((done, _)) = task.filter(|_| i == 0) {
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
                    .padding(edges(0.0, 0.0, 3.0, 0.0))
                    .child(
                        El::text(bullet, body_size, body_color)
                            .size(Size::Fixed(w), Size::Fixed(line_h)),
                    )
            };
            items.push((
                line_h,
                row()
                    .size(Size::Grow(1.0), Size::Fixed(line_h))
                    .gap(0.0)
                    .align(Align::Start)
                    .child(marker)
                    .child(rich_line(&line, body_size, body_color, ctx.chat_w - inset)),
            ));
        }
        if item_index + 1 < bullets.len() {
            // `space-y-0.75` between items (NativeChatMarkdown.tsx:190).
            items.push((LIST_ITEM_GAP_PX, blank(LIST_ITEM_GAP_PX)));
        }
    }
    let margin = ctx.block_margin();
    items.push((margin, blank(margin)));
    items
}

fn quote_items(ctx: &MarkdownCtx<'_>, quote: &str, prev_margin: f32) -> Vec<(f32, El)> {
    let (body_size, line_h) = (ctx.body_size, ctx.line_h);
    // `my-3 border-s-2 border-border/70 ps-3` (comment-markdown-element-renderers.tsx:321): the
    // text sits 14px right of the block edge and the margins are 12px.
    let text_w = (ctx.lane_w - QUOTE_TEXT_INSET_PX).max(40.0);
    let lines = wrap_inline_to_width(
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
    let quote_h = lines.len() as f32 * line_h + QUOTE_VERTICAL_INSET_PX;
    let top_up = (quote_margin - prev_margin).max(0.0);
    let quote_item = usize::from(top_up > 0.0);
    let mut body_col = col()
        .size(
            Size::Grow(1.0),
            Size::Fixed(quote_h - QUOTE_VERTICAL_INSET_PX),
        )
        .gap(0.0);
    let mut aligner = Aligner::new(&crate::markdown::inline_plain(quote), false);
    for (n, line) in lines.iter().enumerate() {
        record_rich(
            &mut aligner,
            (
                quote_item,
                QUOTE_PAD_Y_PX + n as f32 * line_h,
                line_h,
                QUOTE_TEXT_INSET_PX,
            ),
            line,
            body_size,
        );
    }
    for line in lines {
        body_col = body_col.child(rich_line(
            &line,
            body_size,
            muted(),
            ctx.chat_w - QUOTE_TEXT_INSET_PX,
        ));
    }
    let border = t().border;
    let quote_el = row()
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
        .child(body_col);
    let mut items = Vec::new();
    if top_up > 0.0 {
        items.push((top_up, blank(top_up)));
    }
    items.push((quote_h, quote_el));
    items.push((quote_margin, blank(quote_margin)));
    items
}
