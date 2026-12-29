//! Mouse in the composer field: press, drag, release.

use super::*;
use crate::State;

impl State {
    // ---- pointer -----------------------------------------------------------------------------

    /// A press at `(x, y)` inside the composer field: place the caret (Shift extends), double
    /// click selects a word, triple click the line, and a drag selects.
    pub(crate) fn composer_pointer_down(&mut self, x: f32, y: f32, shift: bool) -> bool {
        if !self.point_in_composer_field(x, y) {
            return false;
        }
        let Some(index) = self.composer_index_at(x, y) else {
            return false;
        };
        let clicks = self.composer.fields.register_click(x, y);
        self.click_composer_field();
        self.composer.preedit.clear();
        self.edit_draft(|field| match clicks {
            2 => {
                let text = field.text();
                let start = lumen_core::textfield::boundary::word_left(
                    text,
                    lumen_core::textfield::boundary::next(text, index),
                );
                let end = lumen_core::textfield::boundary::word_right(text, start);
                field.select(start.min(index)..end.max(index));
            }
            3 => {
                let text = field.text();
                let start = lumen_core::textfield::boundary::line_start(text, index);
                let end = lumen_core::textfield::boundary::line_end(text, index);
                field.select(start..end);
            }
            _ => field.move_to(index, shift),
        });
        self.composer.fields.drag = (clicks == 1).then_some(FieldDrag::Composer);
        true
    }

    /// Drag-extend the composer selection to the pointer. `true` when it changed.
    pub(crate) fn composer_pointer_drag(&mut self, x: f32, y: f32) -> bool {
        if self.composer.fields.drag != Some(FieldDrag::Composer) {
            return false;
        }
        let Some((boxed, geometry)) = self.composer_box() else {
            return false;
        };
        // Past the top or bottom edge the field scrolls with the drag.
        if y < boxed.text_top {
            self.composer.fields.scroll =
                (self.composer.fields.scroll - COMPOSER_LINE_H * 0.5).max(0.0);
        } else if y > boxed.field_bottom {
            self.composer.fields.scroll =
                (self.composer.fields.scroll + COMPOSER_LINE_H * 0.5).min(geometry.max_scroll());
        }
        let Some(index) = self.composer_index_at(x, y) else {
            return false;
        };
        let before = (
            self.composer.cursor,
            self.composer.fields.draft.anchor(),
            self.composer.fields.scroll.to_bits(),
        );
        self.edit_draft(|field| field.move_to(index, true));
        // `ensure_composer_caret_visible` may fight the edge scroll; the drag wins.
        before
            != (
                self.composer.cursor,
                self.composer.fields.draft.anchor(),
                self.composer.fields.scroll.to_bits(),
            )
    }

    pub(crate) fn field_pointer_up(&mut self) {
        self.composer.fields.drag = None;
        self.composer.fields.drag_field = None;
        self.composer.fields.drag_scm = None;
    }
}
