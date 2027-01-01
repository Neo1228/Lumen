//! A drawn Mermaid diagram in place of its fence. A fence still being drawn keeps its ordinary
//! code block; one that cannot be drawn keeps it too, under a line that says so.

use crate::state::{DiagramPalette, MermaidBlockView};
use crate::theme_tokens::SPACE_XL;
use crate::view::chat::blocks::MarkdownCtx;
use crate::view::chat::metrics::{
    BLOCK_BORDER_INSET_PX, CODE_BORDER_PX, CODE_HEADER_GAP_PX, CODE_HEADER_H_PX,
    CODE_HEADER_PAD_X_PX, CODE_MIN_W_PX,
};
use crate::view::i18n::tr;
use crate::view::inspector::viewer::document_image;
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::{
    FS_SMALL, RADIUS_LG, accent, code_bg, code_border, dim, edges, fg_text, muted,
};
use crate::view::widgets::blank;

/// Tallest a diagram is drawn.
const MAX_H: f32 = 440.0;
/// Padding around the picture.
const PAD: f32 = SPACE_XL;
/// Height of the line above a code block that could not be drawn.
const NOTE_H: f32 = 20.0;

/// Whether a fence language names a Mermaid diagram.
pub(super) fn is_mermaid(lang: &str) -> bool {
    matches!(lang.trim().to_ascii_lowercase().as_str(), "mermaid" | "mmd")
}

/// What stands for a Mermaid fence.
pub(super) enum Drawn {
    /// The diagram, instead of the code block.
    Picture(Vec<(f32, El)>),
    /// A line to put above the code block.
    Failed(Box<(f32, El)>),
    /// Nothing yet.
    Pending,
}

fn palette() -> DiagramPalette {
    let background = code_bg();
    // The nodes are the ground, moved towards the text colour.
    let mix = |share: f32| {
        let ink = fg_text();
        let side = |from: u8, to: u8| {
            (f32::from(from) + (f32::from(to) - f32::from(from)) * share).round() as u8
        };
        [
            side(background.r, ink.r),
            side(background.g, ink.g),
            side(background.b, ink.b),
        ]
    };
    let solid = |color: Color| [color.r, color.g, color.b];
    DiagramPalette {
        dark: crate::theme_tokens::is_dark(),
        background: solid(background),
        node: mix(0.07),
        alternate: mix(0.13),
        border: mix(0.45),
        text: solid(fg_text()),
        line: solid(accent()),
    }
}

/// The items for the fence with `source`.
pub(super) fn mermaid_items(ctx: &MarkdownCtx<'_>, source: &str, prev_margin: f32) -> Drawn {
    let box_w = (ctx.chat_w - BLOCK_BORDER_INSET_PX).max(CODE_MIN_W_PX);
    let diagram = match ctx.state.mermaid_block(source, palette()) {
        MermaidBlockView::Ready(diagram) => diagram,
        MermaidBlockView::Pending => return Drawn::Pending,
        MermaidBlockView::Failed(_) => {
            let text = fit_text(&tr("viewer.mermaid.not_drawn"), FS_SMALL, box_w, false);
            let line = El::text(text, FS_SMALL, muted())
                .key("viewer.mermaid.not_drawn")
                .size(Size::Fixed(box_w), Size::Fixed(NOTE_H));
            return Drawn::Failed(Box::new((NOTE_H, line)));
        }
    };
    let Some(image) = document_image(&diagram.bitmap) else {
        return Drawn::Pending;
    };
    let (natural_w, natural_h) = (diagram.width.max(1.0), diagram.height.max(1.0));
    let scale = ((box_w - 2.0 * PAD - 2.0 * CODE_BORDER_PX) / natural_w)
        .min(MAX_H / natural_h)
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
    let margin = ctx.wide_margin();
    let mut items = Vec::new();
    if prev_margin < margin {
        items.push((margin - prev_margin, blank(margin - prev_margin)));
    }
    items.push((block_h, block));
    items.push((margin, blank(margin)));
    Drawn::Picture(items)
}
