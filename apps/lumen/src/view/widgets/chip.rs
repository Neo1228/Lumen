//! The toned chip and the selectable filter chip. Text badges with explicit metrics use
//! `badge_pill`.

use crate::theme_tokens::fg_u8;
use crate::view::prelude::*;
use crate::view::text::fit_text;
use crate::view::theme::{
    ALPHA_HOVER, CONTROL_COMPACT, CONTROL_INNER, FS_CAPTION, FS_SMALL, ICON_SM, LINE_H_SMALL,
    RADIUS_PILL, SPACE_XS, TextRole, fg_text, muted,
};
use crate::view::widgets::is_hovered;
use crate::view::widgets::press::Pressable;

/// Colour family of a chip.
#[derive(Clone, Copy, Debug)]
pub(in crate::view) enum ChipTone {
    /// Explicit fill, ink and border.
    Custom(Color, Color, Color),
    /// A soft wash of one hue with that hue as ink: status and category labels
    /// (`Tint(green())` success, `Tint(yellow())` warning, `Tint(red())` danger).
    Tint(Color),
}

impl ChipTone {
    fn colors(self) -> (Color, Color, Color) {
        match self {
            Self::Custom(fill, ink, border) => (fill, ink, border),
            Self::Tint(hue) => (
                crate::theme_tokens::mix(hue, t().surface, 12.0),
                hue,
                crate::theme_tokens::mix(hue, t().surface, 30.0),
            ),
        }
    }
}

/// Description of one chip. Build with [`Chip::new`] and chain the builders.
#[derive(Clone, Copy, Debug)]
pub(in crate::view) struct Chip<'a> {
    label: &'a str,
    tone: ChipTone,
    width: f32,
    radius: f32,
    icon: Option<&'static str>,
}

impl<'a> Chip<'a> {
    /// Height of a static chip.
    const HEIGHT: f32 = CONTROL_INNER;
    /// Height of a filter chip.
    const FILTER_HEIGHT: f32 = CONTROL_COMPACT;

    pub(in crate::view) fn new(label: &'a str) -> Self {
        Self {
            label,
            tone: ChipTone::Custom(t().fill, t().text, t().border),
            width: 64.0,
            radius: RADIUS_PILL,
            icon: None,
        }
    }

    /// A 12px glyph before the label, in the label's ink. The width includes it.
    pub(in crate::view) fn icon(mut self, svg: &'static str) -> Self {
        self.icon = Some(svg);
        self
    }

    /// Width the glyph and its gap take from the label.
    fn icon_w(&self) -> f32 {
        self.icon.map_or(0.0, |_| ICON_SM + SPACE_XS)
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

    /// The static chip.
    pub(in crate::view) fn view(&self) -> El {
        let (fill, ink, border) = self.tone.colors();
        let room = (self.width - 16.0 - self.icon_w()).max(8.0);
        let shown = fit_text(self.label, FS_CAPTION, room, true);
        row()
            .label(self.label)
            .gap(SPACE_XS)
            .size(Size::Fixed(self.width), Size::Fixed(Self::HEIGHT))
            .fill(fill)
            .border(border, 1.0)
            .radius(self.radius.min(Self::HEIGHT / 2.0))
            .center()
            .children(self.icon.map(|svg| El::icon(svg, ICON_SM, ink)))
            .child(
                El::text(shown, FS_CAPTION, ink)
                    .medium()
                    .fit_content()
                    .height(Size::Fixed(TextRole::Caption.style().line)),
            )
    }

    /// A filter toggle keyed `key`: taller, filled while `selected`, washed on hover.
    pub(in crate::view) fn filter(
        &self,
        state: &State,
        key: &str,
        selected: bool,
        press: impl Fn(&mut State) + 'static,
    ) -> El {
        let (fill, border) = if selected {
            (t().selected, Color::TRANSPARENT)
        } else if is_hovered(state, key) {
            (fg_u8(ALPHA_HOVER), t().border_raised)
        } else {
            (Color::TRANSPARENT, t().border_raised)
        };
        let ink = if selected { fg_text() } else { muted() };
        // Fitted as bold, the nearest measure to the medium weight it is painted with.
        let shown = fit_text(
            self.label,
            FS_SMALL,
            self.width - 12.0 - self.icon_w(),
            true,
        );
        Pressable::new(key, self.label).rest(fill).build(
            row()
                .size(Size::Fixed(self.width), Size::Fixed(Self::FILTER_HEIGHT))
                .border(border, 1.0)
                .radius(self.radius)
                .checked(selected)
                .gap(SPACE_XS)
                .center()
                .children(self.icon.map(|svg| El::icon(svg, ICON_SM, ink)))
                .child(crate::view::widgets::fixed_label_medium(
                    &shown,
                    FS_SMALL,
                    ink,
                    LINE_H_SMALL,
                )),
            press,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tint_chip_washes_its_hue_and_keeps_it_as_ink() {
        let (fill, ink, border) = ChipTone::Tint(t().success).colors();
        assert_eq!(ink, t().success);
        assert_ne!(fill, ink);
        assert_ne!(border, fill);
    }

    #[test]
    fn an_icon_leads_the_label_and_a_plain_chip_has_none() {
        assert_eq!(Chip::new("Run").view().children.len(), 1);
        let with = Chip::new("Run").icon("<svg/>").view();
        assert_eq!(with.children.len(), 2);
        assert_eq!(with.label.as_deref(), Some("Run"));
    }
}
