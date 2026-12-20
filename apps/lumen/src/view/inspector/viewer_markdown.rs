//! Rendered Markdown of the open file (`/preview`), drawn a window of blocks at a time.
//!
//! A document is parsed and laid out once (block tops and margins only, see
//! [`index_markdown`]); each frame then builds the blocks that overlap the viewport. The cost of
//! a frame follows the window, not the file.

use std::cell::RefCell;
use std::rc::Rc;

use crate::markdown::Block;
use crate::view::chat::blocks::{MarkdownIndex, build_markdown_window_with, index_markdown_with};
use crate::view::prelude::*;
use crate::view::theme::fg_body;

/// Body type size of the preview.
const BODY_SIZE: f32 = 13.0;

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
    blocks: Rc<[Block]>,
    layout: Option<(LayoutKey, Rc<MarkdownIndex>)>,
}

thread_local! {
    static CACHE: RefCell<Option<Cached>> = const { RefCell::new(None) };
}

/// Parsed blocks and block layout of the open file at `content_w`, cached across frames.
fn cached_layout(
    state: &State,
    lines: &[String],
    content_w: f32,
) -> (Rc<[Block]>, Rc<MarkdownIndex>) {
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
            _ => Cached {
                text: key.text,
                blocks: Rc::from(crate::markdown::parse_blocks(&lines.join("\n"))),
                layout: None,
            },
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
        (Rc::clone(&entry.blocks), index)
    })
}

/// Rendered Markdown of the open file, scrolled by `viewer_scroll`.
pub(super) fn viewer_markdown_preview(
    state: &State,
    lines: &[String],
    width: f32,
    body_h: f32,
) -> El {
    let content_w = (width - 28.0).clamp(120.0, 640.0);
    let (blocks, index) = cached_layout(state, lines, content_w);
    let total_h = index.total_height();
    let view_h = (body_h - 16.0).max(40.0);
    if let Some(viewer) = state.inspector().viewer {
        state.report_viewer_extent(&viewer.path, total_h, view_h);
    }
    let max_scroll = (total_h - view_h).max(0.0);
    let scroll_top = state.scroll().viewer_scroll.clamp(0.0, max_scroll);
    let mut content = col()
        .size(Size::Fixed(content_w), Size::Fixed(total_h.max(view_h)))
        .gap(0.0);
    let range = index.blocks_in(scroll_top, scroll_top + view_h);
    let window = build_markdown_window_with(
        state,
        &blocks,
        &index,
        range,
        content_w,
        BODY_SIZE,
        fg_body(),
        true,
    );
    for (block_top, items) in window {
        let mut y = block_top;
        for (h, el) in items {
            let start = y;
            y += h;
            if y <= scroll_top + 0.5 || start >= scroll_top + view_h - 0.5 {
                continue;
            }
            content = content.child(
                row()
                    .size(Size::Fixed(content_w), Size::Fixed(h))
                    .absolute(0.0, start - scroll_top)
                    .child(el),
            );
        }
    }
    row()
        .size(Size::Fixed(width), Size::Fixed(body_h))
        .justify(Justify::Center)
        .padding(Edges::xy(0.0, 8.0))
        .child(
            col()
                .size(Size::Fixed(content_w), Size::Fixed(view_h))
                .clip()
                .child(content),
        )
}
