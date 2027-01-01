//! Rendered Markdown of the open file (`/preview`), drawn a window of blocks at a time.
//!
//! A document is parsed and laid out once (block tops and margins only, see
//! `index_markdown_with`); each frame then builds the blocks that overlap the viewport. The cost of
//! a frame follows the window, not the file.

use crate::view::theme::FS_CAPTION;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::markdown::Block;
use crate::theme_tokens::RADIUS_XS;
use crate::view::chat::blocks::{MarkdownIndex, build_markdown_window_with, index_markdown_with};
use crate::view::chat::select;
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{SPACE_LG, edges, fg_body, muted, over, t};
use crate::view::widgets::ElExt as _;
use crate::view::theme::{FS_BODY, FS_SMALL, LINE_H_BODY, LINE_H_SMALL, RADIUS_MD, SPACE_3XL, SPACE_4XL, SPACE_MD, SPACE_XL};
use crate::view::theme::{CONTROL_COMPACT};

/// Body type size of the preview.
const BODY_SIZE: f32 = FS_BODY;
/// Reading column width in em.
const MEASURE_EM: f32 = 60.0;
/// Page padding: 32px at the sides, 24px above and below.
const PAD_X: f32 = SPACE_4XL;
const PAD_Y: f32 = SPACE_3XL;
/// Front-matter card: 12px by 8px padding, 1px border, 10px label (line height 1.7), then the raw
/// text in a box (1em margin, 14px by 18px padding, line height 1.55, a 6% white wash in dark,
/// `#f6f8fa` in light) capped at 192px, with 16px below the card.
const FRONT_PAD_X: f32 = SPACE_LG;
const FRONT_PAD_Y: f32 = SPACE_MD;
const FRONT_LABEL_H: f32 = CONTROL_COMPACT;
const FRONT_GAP: f32 = SPACE_XL;
const PRE_MARGIN_Y: f32 = SPACE_LG;
const PRE_PAD_X: f32 = SPACE_XL;
const PRE_PAD_Y: f32 = SPACE_LG;
const PRE_BORDER: f32 = 1.0;
const PRE_RADIUS: f32 = RADIUS_MD;
const PRE_FONT: f32 = FS_SMALL;
const PRE_LINE_H: f32 = LINE_H_BODY;
const PRE_MAX_H: f32 = 192.0;
/// Height of the card around the raw text: border 2, padding 16, label 24, gap 12 and 12 below the
/// text.
const FRONT_CHROME_H: f32 = 2.0 + FRONT_PAD_Y * 2.0 + FRONT_LABEL_H + 12.0 + PRE_MARGIN_Y;

/// What the cached layout was made for: the file text, the column width and the code-block wrap
/// toggles (they change a block's height).
#[derive(Clone, Copy, PartialEq, Eq)]
struct LayoutKey {
    text: u64,
    width_bits: u32,
    wraps: usize,
    /// Rendered diagrams change block heights.
    diagrams: u64,
}

struct Cached {
    text: u64,
    /// The YAML block at the top of the file, shown as a card above the page.
    front: Option<Rc<[String]>>,
    blocks: Rc<[Block]>,
    layout: Option<(LayoutKey, Rc<MarkdownIndex>)>,
}

thread_local! {
    static CACHE: RefCell<Option<Cached>> = const { RefCell::new(None) };
    /// Window x of the left edge and y of the bottom edge of the body being built, when the
    /// preview's text may be selected.
    static ANCHOR: Cell<Option<(f32, f32)>> = const { Cell::new(None) };
}

/// Where the preview built next sits in the window; `None` records nothing.
pub(in crate::view) fn set_preview_anchor(anchor: Option<(f32, f32)>) {
    ANCHOR.with(|cell| cell.set(anchor));
}

/// Build with the anchor moved `dx` to the right (the preview half of a split body).
pub(super) fn shifted_preview(dx: f32, build: impl FnOnce() -> El) -> El {
    let before = ANCHOR.with(Cell::get);
    set_preview_anchor(before.map(|(x, bottom)| (x + dx, bottom)));
    let out = build();
    set_preview_anchor(before);
    out
}

/// Parsed blocks and block layout of the open file at `content_w`, cached across frames.
type CachedLayout = (Option<Rc<[String]>>, Rc<[Block]>, Rc<MarkdownIndex>);

fn cached_layout(
    state: &State,
    lines: &lumen_core::textlines::TextLines,
    content_w: f32,
) -> CachedLayout {
    let key = LayoutKey {
        text: state.viewer_identity(),
        width_bits: content_w.to_bits(),
        wraps: state.code_wrap_signature(),
        diagrams: state.mermaid_revision(),
    };
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        let entry = match cache.take() {
            Some(entry) if entry.text == key.text => entry,
            _ => {
                let text = lines.join("\n");
                let (front, body) = match crate::markdown::split_front_matter(&text) {
                    Some((front, body)) => (
                        Some(Rc::from(
                            front.lines().map(str::to_owned).collect::<Vec<_>>(),
                        )),
                        body,
                    ),
                    None => (None, text.as_str()),
                };
                Cached {
                    text: key.text,
                    front,
                    blocks: Rc::from(crate::markdown::parse_blocks(body)),
                    layout: None,
                }
            }
        };
        let entry = cache.insert(entry);
        let index = match &entry.layout {
            Some((known, index)) if *known == key => Rc::clone(index),
            _ => {
                let index = Rc::new(index_markdown_with(
                    state,
                    &entry.blocks,
                    content_w,
                    BODY_SIZE,
                    fg_body(),
                    true,
                ));
                entry.layout = Some((key, Rc::clone(&index)));
                index
            }
        };
        (entry.front.clone(), Rc::clone(&entry.blocks), index)
    })
}

/// Height of the front-matter card for `lines` fields (closed: the collapse is empty).
fn front_card_h(lines: usize, open: bool) -> f32 {
    if !open {
        return 0.0;
    }
    let body = PRE_BORDER * 2.0 + PRE_PAD_Y * 2.0 + lines.max(1) as f32 * PRE_LINE_H;
    FRONT_CHROME_H + body.min(PRE_MAX_H)
}

/// The front-matter card: the label row and the YAML fields in a `<pre>` box.
fn front_card(state: &State, fields: &[String], width: f32, open: bool) -> El {
    let h = front_card_h(fields.len(), open);
    let inner_w = (width - 2.0 - FRONT_PAD_X * 2.0).max(20.0);
    let pre_h = (h - FRONT_CHROME_H).max(0.0);
    let (pre_bg, pre_border) = if crate::theme_tokens::is_dark() {
        let wash = crate::view::brand::white(15);
        let bg = over(wash, over(t().fill.alpha(102), t().surface));
        (bg, over(wash, bg))
    } else {
        let bg = crate::view::brand::FRONT_MATTER_FILL_LIGHT;
        (bg, over(crate::view::brand::black(20), bg))
    };
    let mut card = col()
        .key("md.front")
        .size(Size::Fixed(width), Size::Fixed(h))
        .padding(edges(
            FRONT_PAD_X,
            FRONT_PAD_Y,
            FRONT_PAD_X,
            FRONT_PAD_Y + PRE_MARGIN_Y,
        ))
        .gap(SPACE_LG)
        .radius(RADIUS_XS)
        // The border sits over the card's own wash, so the hairline is composited here rather than
        // left to the page behind it.
        .fill(t().fill.alpha(102))
        .border(
            over(
                {
                    let border = t().border;
                    border.alpha((f32::from(border.a) * 0.6) as u8)
                },
                over(t().fill.alpha(102), t().surface),
            ),
            1.0,
        )
        .clip()
        .child(
            crate::view::widgets::press::Pressable::new(
                "md.front.toggle",
                tr("editor_files.viewer.front_matter"),
            )
            .frame(
                row()
                    .key("md.front.toggle")
                    .role("button")
                    .label(tr("editor_files.viewer.front_matter")),
            )
            .size(Size::Fixed(inner_w), Size::Fixed(FRONT_LABEL_H))
            .align(Align::Center)
            .on_press(|s: &mut State| s.toggle_markdown_front_matter())
            .hover_wash(state)
            .child({
                let text = tr("editor_files.viewer.front_matter").to_uppercase();
                let fitted = fit_text(&text, FS_CAPTION, inner_w, true);
                let w = text_width_px(&fitted, FS_CAPTION, true).ceil().min(inner_w);
                El::text(fitted, FS_CAPTION, muted())
                    .medium()
                    .size(Size::Fixed(w), Size::Fixed(LINE_H_SMALL))
            }),
        );
    let _ = state;
    if open {
        let mut pre = col()
            .size(Size::Fixed(inner_w), Size::Fixed(pre_h))
            .padding(edges(
                PRE_PAD_X,
                PRE_PAD_Y + 2.0,
                PRE_PAD_X,
                PRE_PAD_Y - 2.0,
            ))
            .radius(PRE_RADIUS)
            .fill(pre_bg)
            .border(pre_border, PRE_BORDER)
            .clip();
        for line in fields {
            pre = pre.child(
                El::mono(line.clone(), PRE_FONT, muted())
                    .size(Size::Grow(1.0), Size::Fixed(PRE_LINE_H)),
            );
        }
        card = card.child(pre);
    }
    card
}

/// Rendered Markdown of the open file, scrolled by `viewer_scroll`.
pub(super) fn viewer_markdown_preview(
    state: &State,
    lines: &lumen_core::textlines::TextLines,
    width: f32,
    body_h: f32,
) -> El {
    let measure = MEASURE_EM * BODY_SIZE;
    let content_w = (width - PAD_X * 2.0).clamp(120.0, measure);
    let (front, blocks, index) = cached_layout(state, lines, content_w);
    let front_open = state.markdown_front_matter_open();
    let lead = PAD_Y
        + front.as_ref().map_or(0.0, |fields| {
            let card_h = front_card_h(fields.len(), front_open);
            if card_h > 0.0 {
                card_h + FRONT_GAP
            } else {
                0.0
            }
        });
    let total_h = lead + index.total_height() + PAD_Y;
    let view_h = body_h.max(40.0);
    if let Some(viewer) = state.inspector().viewer {
        state.report_viewer_extent(&viewer.path, total_h, view_h);
    }
    let max_scroll = (total_h - view_h).max(0.0);
    let scroll_top = state.scroll().viewer_scroll.clamp(0.0, max_scroll);
    let mut content = col()
        .size(Size::Fixed(content_w), Size::Fixed(view_h))
        .gap(0.0)
        .clip();
    if let Some(fields) = front.as_ref() {
        let top = PAD_Y - scroll_top;
        let h = front_card_h(fields.len(), front_open);
        if h > 0.0 && top + h > 0.0 && top < view_h {
            content = content.child(
                row()
                    .size(Size::Fixed(content_w), Size::Fixed(h))
                    .absolute(0.0, top)
                    .child(front_card(state, fields, content_w, front_open)),
            );
        }
    }
    let first = (scroll_top - lead).max(0.0);
    let range = index.blocks_in(first, first + view_h);
    let origin = ANCHOR
        .with(Cell::get)
        .map(|(x, bottom)| (x + ((width - content_w) / 2.0).max(0.0), bottom - body_h));
    let mut lines = Vec::new();
    let recording = select::enabled();
    select::set_enabled(origin.is_some());
    // One block at a time, so a recorded line knows its block.
    for block in range {
        let mark = select::mark();
        let window = build_markdown_window_with(
            state,
            &blocks,
            &index,
            block..block + 1,
            content_w,
            BODY_SIZE,
            fg_body(),
            true,
        );
        let metas = if origin.is_some() {
            select::finish_message(mark, block)
        } else {
            Vec::new()
        };
        for (block_top, items) in window {
            let mut y = lead + block_top;
            let mut starts = Vec::with_capacity(items.len());
            for (n, (h, el)) in items.into_iter().enumerate() {
                let start = y;
                starts.push(start);
                y += h;
                if y <= scroll_top + 0.5 || start >= scroll_top + view_h - 0.5 {
                    continue;
                }
                let highlights = select::highlights_by(&metas, n, |meta| {
                    state.preview_selection_columns(meta.msg, meta.start, meta.len)
                });
                let el = if highlights.is_empty() {
                    el
                } else {
                    select::with_selection(el, content_w, h, &highlights)
                };
                content = content.child(
                    row()
                        .size(Size::Fixed(content_w), Size::Fixed(h))
                        .absolute(0.0, start - scroll_top)
                        .child(el),
                );
            }
            if let Some(origin) = origin {
                lines.extend(select::place(
                    &metas,
                    &starts,
                    origin,
                    scroll_top,
                    scroll_top + view_h,
                ));
            }
        }
    }
    select::set_enabled(recording);
    if origin.is_some()
        && let Some(viewer) = state.inspector().viewer
    {
        state.report_preview_lines(&viewer.path, lines);
    }
    row()
        .key("viewer.page")
        .size(Size::Fixed(width), Size::Fixed(body_h))
        .justify(Justify::Center)
        .child(content)
}
