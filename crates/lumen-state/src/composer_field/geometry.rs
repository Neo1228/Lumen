//! Composer geometry as the view paints it, and pointer-to-offset mapping.

use lumen_core::dock::PRIMARY_GROUP;

use super::*;
use crate::State;
use crate::types::{CenterTab, FocusArea, PickerKind};

impl State {
    // ---- geometry ----------------------------------------------------------------------------

    pub(super) fn draft_display(&self) -> (String, usize) {
        let cursor = crate::util::clamp_boundary(&self.composer.draft, self.composer.cursor);
        if self.composer.preedit.is_empty() {
            return (self.composer.draft.clone(), cursor);
        }
        let mut display =
            String::with_capacity(self.composer.draft.len() + self.composer.preedit.len());
        display.push_str(&self.composer.draft[..cursor]);
        display.push_str(&self.composer.preedit);
        display.push_str(&self.composer.draft[cursor..]);
        (display, cursor + self.composer.preedit.len())
    }

    /// Geometry of the composer for a lane `lane_w` wide in a pane `pane_h` tall (the view's
    /// own numbers, so paint and pointer mapping share one function).
    pub fn composer_geometry(&self, lane_w: f32, pane_h: f32) -> ComposerGeometry {
        ComposerGeometry::new(self.draft_display().0, lane_w, pane_h)
            .with_chips(self.composer_chips_h())
            .with_banner(self.composer_banner_h(lane_w))
    }

    /// Everything the view paints inside the composer field.
    pub fn composer_paint(&self, lane_w: f32, pane_h: f32) -> ComposerPaint {
        let (display, caret) = self.draft_display();
        let geometry = ComposerGeometry::new(display, lane_w, pane_h)
            .with_chips(self.composer_chips_h())
            .with_banner(self.composer_banner_h(lane_w));
        let preedit =
            (!self.composer.preedit.is_empty()).then(|| caret - self.composer.preedit.len()..caret);
        let selection = if self.composer.preedit.is_empty() {
            self.fields_selection()
        } else {
            None
        };
        let scroll = self
            .composer
            .fields
            .scroll
            .clamp(0.0, geometry.max_scroll());
        ComposerPaint {
            geometry,
            selection,
            preedit,
            caret,
            caret_visible: self.focus() == FocusArea::Chat
                && self.palette.picker == PickerKind::None
                && !self.chats.searching
                && !self.chat_find_is_open(),
            scroll,
        }
    }

    pub(super) fn fields_selection(&self) -> Option<std::ops::Range<usize>> {
        let cursor = crate::util::clamp_boundary(&self.composer.draft, self.composer.cursor);
        let anchor = self.composer.fields.draft.anchor_if_caret_at(cursor)?;
        Some(anchor.min(cursor)..anchor.max(cursor))
    }

    /// The primary pane's screen rect and its chat lane width, or `None` when no composer shows.
    /// Mirrors the view's card placement (`main_pane`/`main_card`: header, card of
    /// `viewport - status - header` height).
    pub(super) fn composer_pane(&self) -> Option<(lumen_core::dock::DockRect, f32)> {
        if self.center_tab() != CenterTab::Chat {
            return None;
        }
        let widths = self.layout_widths();
        let card_w = (widths.main - if widths.inspector > 0.0 { 0.0 } else { 6.0 }).max(320.0);
        let card_h = (self.layout.viewport.1.max(200.0)
            - self.status_bar_h()
            - lumen_core::layout::APP_HEADER_H)
            .max(220.0);
        let body_h = card_h.max(180.0);
        let geometry = self.dock().group_rects(
            lumen_core::dock::DockRect {
                x: 0.0,
                y: 0.0,
                w: card_w,
                h: body_h,
            },
            lumen_core::layout::PANE_CARD_GAP,
        );
        let mut rect = geometry.group(PRIMARY_GROUP)?;
        rect.x += widths.rail + widths.sidebar;
        rect.y += lumen_core::layout::APP_HEADER_H;
        Some((rect, chat_lane_width(rect.w)))
    }

    pub(super) fn composer_box(&self) -> Option<(ComposerBox, ComposerGeometry)> {
        let (rect, lane_w) = self.composer_pane()?;
        let geometry = ComposerGeometry::new(self.draft_display().0, lane_w, rect.h)
            .with_chips(self.composer_chips_h())
            .with_banner(self.composer_banner_h(lane_w));
        let row_top = rect.y + rect.h - geometry.row_h();
        let field_top = row_top + ROW_PAD_TOP + CARD_PAD_TOP + geometry.banner_h + geometry.chips_h;
        let boxed = ComposerBox {
            text_left: rect.x + (rect.w - lane_w) / 2.0 + TEXT_INSET_X,
            text_top: field_top + FIELD_PAD_Y,
            field_bottom: field_top + geometry.field_h,
            lane_w,
        };
        Some((boxed, geometry))
    }

    /// Screen position of the first text row and the field's bottom edge, as pointer mapping
    /// derives it (the view tests compare it with the laid-out scene).
    #[cfg(any(test, feature = "test-support"))]
    pub fn composer_text_origin(&self) -> Option<(f32, f32, f32)> {
        let (boxed, geometry) = self.composer_box()?;
        Some((boxed.text_left, boxed.text_top, geometry.field_h))
    }

    /// Screen rect `(x, y, w, h)` in logical px of the composer caret, where the platform's IME
    /// candidate window should anchor. `None` when no composer shows.
    pub fn composer_caret_rect(&self) -> Option<(f32, f32, f32, f32)> {
        let (boxed, geometry) = self.composer_box()?;
        let caret = self.draft_display().1;
        let line_index = geometry.layout.line_of(caret);
        let line = *geometry.layout.lines.get(line_index)?;
        let prefix = geometry
            .display
            .get(line.start..caret.clamp(line.start, line.end))
            .unwrap_or("");
        let scroll = self
            .composer
            .fields
            .scroll
            .clamp(0.0, geometry.max_scroll());
        Some((
            boxed.text_left + composer_measure(prefix),
            boxed.text_top + line_index as f32 * COMPOSER_LINE_H - scroll,
            1.5,
            COMPOSER_LINE_H,
        ))
    }

    /// True when `(x, y)` is inside the composer's text field.
    pub(crate) fn point_in_composer_field(&self, x: f32, y: f32) -> bool {
        let Some((boxed, geometry)) = self.composer_box() else {
            return false;
        };
        let left = boxed.text_left - (TEXT_INSET_X - 0.0);
        x >= left
            && x <= left + boxed.lane_w
            && y >= boxed.text_top - FIELD_PAD_Y
            && y <= boxed.field_bottom
            && geometry.field_h > 0.0
    }

    /// Byte offset in the draft nearest to the screen point.
    pub(super) fn composer_index_at(&self, x: f32, y: f32) -> Option<usize> {
        let (boxed, geometry) = self.composer_box()?;
        let scroll = self
            .composer
            .fields
            .scroll
            .clamp(0.0, geometry.max_scroll());
        let row = ((y - boxed.text_top + scroll) / COMPOSER_LINE_H).floor();
        let row = if row.is_finite() {
            row.max(0.0) as usize
        } else {
            0
        };
        let row = row.min(geometry.layout.lines.len().saturating_sub(1));
        let display_index = geometry.layout.index_at(
            &geometry.display,
            row,
            x - boxed.text_left,
            &composer_measure,
        );
        let cursor = crate::util::clamp_boundary(&self.composer.draft, self.composer.cursor);
        let plen = self.composer.preedit.len();
        Some(if plen == 0 || display_index <= cursor {
            display_index
        } else if display_index < cursor + plen {
            cursor
        } else {
            display_index - plen
        })
    }

    /// Keep the caret line in view after the text or caret changed.
    pub(crate) fn ensure_composer_caret_visible(&mut self) {
        let Some((_, geometry)) = self.composer_box() else {
            return;
        };
        let caret = self.draft_display().1;
        self.composer.fields.scroll = geometry.scroll_to_caret(self.composer.fields.scroll, caret);
    }

    /// Scroll the composer field by the wheel (`delta` > 0 scrolls up). `true` when the pointer
    /// was over a field that can scroll.
    pub(crate) fn composer_wheel(&mut self, x: f32, y: f32, delta: f32) -> bool {
        if !self.point_in_composer_field(x, y) {
            return false;
        }
        let Some((_, geometry)) = self.composer_box() else {
            return false;
        };
        if geometry.max_scroll() <= 0.0 {
            return false;
        }
        self.composer.fields.scroll =
            (self.composer.fields.scroll - delta).clamp(0.0, geometry.max_scroll());
        true
    }
}
