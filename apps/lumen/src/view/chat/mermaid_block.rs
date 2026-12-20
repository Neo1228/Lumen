//! A rendered Mermaid diagram in the Markdown preview of a file. Only a diagram that `mmdc`
//! already produced is drawn here; a fence still rendering, or one the tool is missing for or
//! failed on, keeps its ordinary code block.

use std::cell::RefCell;
use std::sync::Arc;

use lumen_framework::Image;

use crate::state::MermaidBlockView;
use crate::view::chat::blocks::MarkdownCtx;
use crate::view::chat::metrics::{
    BLOCK_BORDER_INSET_PX, CODE_BORDER_PX, CODE_HEADER_GAP_PX, CODE_HEADER_H_PX,
    CODE_HEADER_PAD_X_PX, CODE_MARGIN_PX, CODE_MIN_W_PX,
};
use crate::view::i18n::tr;
use crate::view::prelude::*;
use crate::view::theme::{FS_SMALL, RADIUS_LG, code_bg, code_border, dim, edges};
use crate::view::widgets::blank;

/// Tallest a diagram is drawn.
const MAX_H: f32 = 440.0;
/// Padding around the picture.
const PAD: f32 = 12.0;
/// The PNG is rendered at twice its logical size.
const RENDER_SCALE: f32 = 2.0;

type Entry = (u64, Arc<Image>);

thread_local! {
    static IMAGES: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
}

fn diagram_image(source: &str, png: &[u8]) -> Option<Arc<Image>> {
    let key = lumen_editor::mermaid::source_hash(source);
    if let Some(image) = IMAGES.with(|cache| {
        cache
            .borrow()
            .iter()
            .find(|(known, _)| *known == key)
            .map(|(_, image)| Arc::clone(image))
    }) {
        return Some(image);
    }
    let decoded = lumen_editor::image_decode::decode_png(png).ok()?;
    let image = Image::new(decoded.width, decoded.height, decoded.rgba)?;
    IMAGES.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache.push((key, Arc::clone(&image)));
        while cache.len() > 8 {
            cache.remove(0);
        }
    });
    Some(image)
}

/// Whether a fence language names a Mermaid diagram.
pub(super) fn is_mermaid(lang: &str) -> bool {
    matches!(lang.trim().to_ascii_lowercase().as_str(), "mermaid" | "mmd")
}

/// Items of the diagram block, or `None` to draw the fence as code.
pub(super) fn mermaid_items(
    ctx: &MarkdownCtx<'_>,
    source: &str,
    prev_margin: f32,
) -> Option<Vec<(f32, El)>> {
    let MermaidBlockView::Ready(png) = ctx.state.mermaid_block(source) else {
        return None;
    };
    let image = diagram_image(source, &png)?;
    let box_w = (ctx.chat_w - BLOCK_BORDER_INSET_PX).max(CODE_MIN_W_PX);
    let natural_w = image.width() as f32 / RENDER_SCALE;
    let natural_h = image.height() as f32 / RENDER_SCALE;
    let scale = ((box_w - 2.0 * PAD - 2.0 * CODE_BORDER_PX) / natural_w.max(1.0))
        .min(MAX_H / natural_h.max(1.0))
        .min(1.0);
    let (w, h) = ((natural_w * scale).max(1.0), (natural_h * scale).max(1.0));
    let block_h = 2.0 * CODE_BORDER_PX + CODE_HEADER_H_PX + h + 2.0 * PAD;
    let header = row()
        .size(Size::Grow(1.0), Size::Fixed(CODE_HEADER_H_PX))
        .padding(edges(CODE_HEADER_PAD_X_PX, 0.0, CODE_HEADER_PAD_X_PX, 0.0))
        .gap(CODE_HEADER_GAP_PX)
        .align(Align::Center)
        .child(El::text(tr("viewer.mermaid.label"), FS_SMALL, dim()).fit_content());
    let picture = row()
        .size(Size::Grow(1.0), Size::Fixed(h + 2.0 * PAD))
        .center()
        .child(
            El::image(image)
                .key("viewer.mermaid.diagram")
                .role("img")
                .label(tr("viewer.mermaid.diagram"))
                .size(Size::Fixed(w), Size::Fixed(h)),
        );
    let block = col()
        .key("viewer.mermaid.block")
        .role("group")
        .label(tr("viewer.mermaid.label"))
        .size(Size::Fixed(box_w), Size::Fixed(block_h))
        .fill(code_bg())
        .border(code_border(), CODE_BORDER_PX)
        .radius(RADIUS_LG)
        .clip()
        .child(header)
        .child(picture);
    let mut items = Vec::new();
    if prev_margin < CODE_MARGIN_PX {
        items.push((
            CODE_MARGIN_PX - prev_margin,
            blank(CODE_MARGIN_PX - prev_margin),
        ));
    }
    items.push((block_h, block));
    items.push((CODE_MARGIN_PX, blank(CODE_MARGIN_PX)));
    Some(items)
}
