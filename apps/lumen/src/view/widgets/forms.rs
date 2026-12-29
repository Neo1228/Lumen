//! Form-field chrome shared by settings and dialog inputs: the focus ring and the labelled
//! field with its hint or error.

use crate::view::prelude::*;
use crate::view::text::wrap_to_width;
use crate::view::theme::{FOCUS_RING_W, SPACE_2XS, TextRole, dim, focus_ring, muted, red};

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

/// A labelled form control: a muted caption above it and, below, a hint or the error that makes
/// it invalid. The control paints its own border; give an invalid one the destructive colour.
#[derive(Clone, Copy, Debug)]
pub(in crate::view) struct Field<'a> {
    label: &'a str,
    hint: Option<&'a str>,
    error: Option<&'a str>,
    width: f32,
}

impl<'a> Field<'a> {
    pub(in crate::view) fn new(label: &'a str, width: f32) -> Self {
        Self {
            label,
            hint: None,
            error: None,
            width,
        }
    }

    #[cfg_attr(not(test), allow(dead_code, reason = "adopted as forms migrate"))]
    pub(in crate::view) fn hint(mut self, hint: &'a str) -> Self {
        self.hint = Some(hint);
        self
    }

    /// Say why the value is invalid, in place of the hint, announced as an alert.
    #[cfg_attr(not(test), allow(dead_code, reason = "adopted as forms migrate"))]
    pub(in crate::view) fn error(mut self, error: Option<&'a str>) -> Self {
        self.error = error;
        self
    }

    /// The label, `control` of height `control_h`, and any note; returns the block and its height.
    pub(in crate::view) fn build(self, control: El, control_h: f32) -> (El, f32) {
        let role = TextRole::Caption.style();
        let note = self.error.or(self.hint);
        let lines = note.map_or_else(Vec::new, |note| {
            wrap_to_width(note, role.size, self.width, false)
        });
        let note_h = role.line * lines.len() as f32;
        let mut height = role.line + SPACE_2XS + control_h;
        if !lines.is_empty() {
            height += SPACE_2XS + note_h;
        }
        let mut block = col()
            .gap(SPACE_2XS)
            .size(Size::Fixed(self.width), Size::Fixed(height))
            .child(
                El::text(self.label.to_owned(), role.size, muted())
                    .size(Size::Fixed(self.width), Size::Fixed(role.line)),
            )
            .child(control);
        if !lines.is_empty() {
            let ink = if self.error.is_some() { red() } else { dim() };
            let mut text = col().size(Size::Fixed(self.width), Size::Fixed(note_h));
            for line in lines {
                text = text.child(
                    El::text(line, role.size, ink)
                        .fit_content()
                        .height(Size::Fixed(role.line)),
                );
            }
            if let Some(error) = self.error {
                text = text.role("alert").label(error.to_owned());
            }
            block = block.child(text);
        }
        (block, height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control() -> El {
        row().size(Size::Fixed(200.0), Size::Fixed(30.0))
    }

    #[test]
    fn a_field_adds_room_for_its_note_and_an_error_replaces_the_hint() {
        let (_, plain) = Field::new("Name", 200.0).build(control(), 30.0);
        assert_eq!(plain, 16.0 + 2.0 + 30.0);
        let (hinted, taller) = Field::new("Name", 200.0)
            .hint("Short")
            .build(control(), 30.0);
        assert_eq!(taller, plain + 2.0 + 16.0);
        assert_eq!(hinted.children.len(), 3);
        let (failed, _) = Field::new("Name", 200.0)
            .hint("Short")
            .error(Some("Taken"))
            .build(control(), 30.0);
        let note = failed.children.last().expect("the error note");
        assert_eq!(note.role.as_deref(), Some("alert"));
        assert_eq!(note.label.as_deref(), Some("Taken"));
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
