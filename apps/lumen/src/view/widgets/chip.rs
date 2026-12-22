//! The toned chip. Text badges with explicit metrics use `badge_pill`.

use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::{FS_TINY, RADIUS_PILL};

/// Colour family of a chip.
#[derive(Clone, Copy, Debug)]
pub(in crate::view) enum ChipTone {
    /// Explicit fill, ink and border.
    Custom(Color, Color, Color),
}

/// Description of one chip. Build with [`Chip::new`] and chain the builders.
#[derive(Clone, Copy, Debug)]
pub(in crate::view) struct Chip<'a> {
    label: &'a str,
    tone: ChipTone,
    width: f32,
    radius: f32,
}

impl<'a> Chip<'a> {
    const HEIGHT: f32 = 20.0;

    pub(in crate::view) fn new(label: &'a str) -> Self {
        Self {
            label,
            tone: ChipTone::Custom(t().secondary, t().foreground, t().border),
            width: 64.0,
            radius: RADIUS_PILL,
        }
    }

    pub(in crate::view) fn tone(mut self, tone: ChipTone) -> Self {
        self.tone = tone;
        self
    }

    pub(in crate::view) fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub(in crate::view) fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    pub(in crate::view) fn view(&self) -> El {
        let ChipTone::Custom(fill, ink, border) = self.tone;
        let shown = fit_text(self.label, FS_TINY, (self.width - 16.0).max(8.0), true);
        row()
            .label(self.label)
            .size(Size::Fixed(self.width), Size::Fixed(Self::HEIGHT))
            .fill(fill)
            .border(border, 1.0)
            .radius(self.radius.min(Self::HEIGHT / 2.0))
            .center()
            .child(
                El::text(shown, FS_TINY, ink)
                    .medium()
                    .fit_content()
                    .height(Size::Fixed(14.0)),
            )
    }
}
