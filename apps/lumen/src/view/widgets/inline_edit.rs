//! The inline rename field: a title swapped for a bordered input in place. State owns the text
//! and the keys: Enter commits, Escape cancels, and focus moving away commits.

use crate::view::prelude::*;
use crate::view::text::{fit_text, text_width_px};
use crate::view::theme::{CONTROL_COMPACT, FS_SMALL, RADIUS_SM, SPACE_SM, TextRole, muted};
use lumen_framework::AccessInfo;

/// Description of one inline field. Build it with `InlineEdit::new`, then draw it with `view`.
#[derive(Clone, Copy, Debug)]
pub(in crate::view) struct InlineEdit<'a> {
    pub key: &'a str,
    /// Accessible name, also shown as the placeholder of an empty field.
    pub label: &'a str,
    pub text: &'a str,
    /// Caret position in characters.
    pub caret: usize,
    pub width: f32,
}

impl InlineEdit<'_> {
    pub(in crate::view) fn view(&self) -> El {
        let line = TextRole::Label.style().line;
        let text_w = (self.width - 2.0 * SPACE_SM).max(20.0);
        let shown = fit_text(self.text, FS_SMALL, (self.width - 14.0).max(24.0), false);
        // Selection offsets are bytes; the caret counts characters.
        let caret = self
            .text
            .char_indices()
            .nth(self.caret)
            .map_or(self.text.len(), |(at, _)| at);
        let mut field = row()
            .key(self.key)
            .role("textbox")
            .label(self.label)
            .access(
                AccessInfo::default()
                    .with_value(self.text)
                    .with_selection(caret, caret),
            )
            .size(Size::Fixed(self.width), Size::Fixed(CONTROL_COMPACT))
            .padding(Edges::xy(SPACE_SM, 0.0))
            .border(t().accent, 1.0)
            .radius(RADIUS_SM)
            .align(Align::Center);
        let (content, color) = if self.text.is_empty() {
            (self.label.to_owned(), muted())
        } else {
            (shown.clone(), t().text)
        };
        field = field
            .child(El::text(content, FS_SMALL, color).size(Size::Fixed(text_w), Size::Fixed(line)));
        // A cut text no longer shows where the caret sits.
        if shown.chars().count() >= self.text.chars().count() {
            let before: String = self.text.chars().take(self.caret).collect();
            let x = (text_width_px(&before, FS_SMALL, false) * 2.0).round() / 2.0;
            field = field.child(
                row()
                    .size(Size::Fixed(1.0), Size::Fixed(line))
                    .absolute(SPACE_SM + x, (CONTROL_COMPACT - line) / 2.0)
                    .fill(t().text),
            );
        }
        field
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(text: &str, caret: usize) -> El {
        InlineEdit {
            key: "x.rename",
            label: "Name",
            text,
            caret,
            width: 120.0,
        }
        .view()
    }

    #[test]
    fn an_empty_field_shows_its_name_and_a_cut_one_hides_the_caret() {
        assert_eq!(field("", 0).role.as_deref(), Some("textbox"));
        assert_eq!(field("", 0).children.len(), 2);
        let long = "a name far too long for this narrow field to hold at all";
        assert_eq!(field(long, 4).children.len(), 1);
    }

    #[test]
    fn the_field_exposes_its_text_and_a_byte_caret() {
        let el = field("né", 2);
        let access = el.access.as_deref().expect("access facts");
        assert_eq!(access.value.as_deref(), Some("né"));
        assert_eq!(access.selection, Some((3, 3)));
    }
}
