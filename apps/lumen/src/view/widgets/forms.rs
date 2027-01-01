//! Form-field chrome shared by settings and dialog inputs: the focus ring and the labelled
//! field.

use super::{spacer, text_line};
use crate::icons::{self, AppIcon};
use crate::view::prelude::*;
use crate::view::settings::fields::control_fill;
use crate::view::text::fit_text;
use crate::view::theme::{FOCUS_RING_W, FS_BODY, ICON_MD, RADIUS_MD, SPACE_2XS, SPACE_MD, SPACE_LG, TextRole, control_border, dim, fg_text, focus_ring, muted};
use lumen_framework::AccessInfo;
use crate::view::theme::{CONTROL_LARGE, SPACE_XS};
use crate::view::theme::LINE_H_BODY;

/// Wrap a focused text field in a 3px outer ring at half strength (opaque under High Contrast),
/// as `focus-visible:ring-[3px]` paints outside the 1px border.
pub(in crate::view) fn input_frame(field: El, width: f32, height: f32, radius: f32) -> El {
    let ring = row()
        .size(
            Size::Fixed(width + 2.0 * FOCUS_RING_W),
            Size::Fixed(height + 2.0 * FOCUS_RING_W),
        )
        .absolute(-FOCUS_RING_W, -FOCUS_RING_W)
        .border(focus_ring(), FOCUS_RING_W)
        .radius(radius + FOCUS_RING_W);
    col()
        .size(Size::Fixed(width), Size::Fixed(height))
        .child(ring)
        .child(field)
}

/// Height of a page's search bar.
pub(in crate::view) const SEARCH_BOX_H: f32 = CONTROL_LARGE;

/// The bordered bar of a page's search: the glyph, then what the caller adds.
pub(in crate::view) fn search_frame(width: f32) -> El {
    row()
        .size(Size::Fixed(width), Size::Fixed(SEARCH_BOX_H))
        .fill(control_fill())
        .border(control_border(), 1.0)
        .radius(RADIUS_MD)
        .padding(Edges::xy(SPACE_LG, 0.0))
        .align(Align::Center)
        .gap(SPACE_MD)
        .child(El::icon(icons::svg(AppIcon::Search), ICON_MD, muted()))
}

/// The search bar of a page that itself receives the typed keys, showing `query` or the
/// placeholder, with `clear` at the far end.
pub(in crate::view) fn search_box(
    key: &str,
    placeholder: String,
    query: &str,
    width: f32,
    clear: Option<El>,
) -> El {
    let (shown, color) = if query.is_empty() {
        (placeholder.as_str(), dim())
    } else {
        (query, fg_text())
    };
    let text = text_line(
        fit_text(shown, FS_BODY, (width - 110.0).max(60.0), false),
        FS_BODY,
        color,
        LINE_H_BODY,
    );
    let mut el = search_frame(width)
        .key(key)
        .role("textbox")
        .focusable(true)
        .access(AccessInfo::default().with_value(query))
        .label(placeholder)
        .on_press(|_s: &mut State| {})
        .child(text)
        .child(spacer());
    if let Some(clear) = clear {
        el = el.child(clear);
    }
    el
}

/// A form control under its muted caption.
#[derive(Clone, Copy, Debug)]
pub(in crate::view) struct Field<'a> {
    label: &'a str,
    width: f32,
}

impl<'a> Field<'a> {
    pub(in crate::view) fn new(label: &'a str, width: f32) -> Self {
        Self { label, width }
    }

    /// The label and `control` of height `control_h`; returns the block and its height.
    pub(in crate::view) fn build(self, control: El, control_h: f32) -> (El, f32) {
        let role = TextRole::Caption.style();
        let height = role.line + SPACE_2XS + control_h;
        let block = col()
            .gap(SPACE_XS)
            .size(Size::Fixed(self.width), Size::Fixed(height))
            .child(
                El::text(self.label.to_owned(), role.size, muted())
                    .size(Size::Fixed(self.width), Size::Fixed(role.line)),
            )
            .child(control);
        (block, height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_stacks_its_caption_over_the_control() {
        let control = row().size(Size::Fixed(200.0), Size::Fixed(30.0));
        let (block, height) = Field::new("Name", 200.0).build(control, 30.0);
        assert_eq!(height, 16.0 + 2.0 + 30.0);
        assert_eq!(block.children.len(), 2);
    }

    #[test]
    fn the_focus_ring_is_opaque_under_high_contrast() {
        crate::theme_tokens::set_high_contrast(false);
        assert_eq!(focus_ring().a, 255);
        crate::theme_tokens::set_high_contrast(true);
        assert_eq!(focus_ring().a, 255);
        crate::theme_tokens::set_high_contrast(false);
    }
}
