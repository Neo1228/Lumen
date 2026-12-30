//! Form-field chrome shared by settings and dialog inputs: the focus ring and the labelled
//! field.

use crate::view::prelude::*;
use crate::view::theme::{FOCUS_RING_W, SPACE_2XS, TextRole, focus_ring, muted};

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
            .gap(SPACE_2XS)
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
        assert_eq!(focus_ring().a, 128);
        crate::theme_tokens::set_high_contrast(true);
        assert_eq!(focus_ring().a, 255);
        crate::theme_tokens::set_high_contrast(false);
    }
}
