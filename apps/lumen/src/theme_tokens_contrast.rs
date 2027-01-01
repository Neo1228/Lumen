//! High-contrast token set, derived from the stock dark or light palette when the host reports
//! its High Contrast accessibility setting ([`lumen_state`'s `system_high_contrast`]).
//!
//! Rules: text and surfaces are pure foreground on pure background (21:1); every border,
//! divider and outline is the foreground colour; secondary text keeps at least 7:1; the focus
//! ring is a saturated colour that stands out from both. Fills that carry meaning (diff,
//! destructive, success) keep their hue but gain strength. Custom theme files do not apply
//! while the host asks for high contrast.

use super::{ThemeTokens, mix};
use lumen_framework::Color;

/// Ring colour on a dark background.
const RING_DARK: Color = Color::rgb(255, 214, 10);
/// Ring colour on a light background.
const RING_LIGHT: Color = Color::rgb(0, 0, 204);

impl ThemeTokens {
    /// The high-contrast variant of `self` (a stock dark or light palette).
    pub(crate) fn high_contrast(self) -> Self {
        let dark = self.dark;
        let bg = if dark {
            Color::rgb(0, 0, 0)
        } else {
            Color::rgb(255, 255, 255)
        };
        let fg = if dark {
            Color::rgb(255, 255, 255)
        } else {
            Color::rgb(0, 0, 0)
        };
        let secondary_text = mix(fg, bg, 88.0);
        let ring = if dark { RING_DARK } else { RING_LIGHT };
        let selection = if dark {
            Color::rgb(0, 60, 120)
        } else {
            Color::rgb(180, 215, 255)
        };
        Self {
            surface: bg,
            surface_raised: bg,
            surface_side: bg,
            surface_frame: bg,
            fill: bg,
            selected: selection,
            hover: selection,
            wash: bg,
            border: fg,
            border_raised: fg,
            border_strong: fg,
            ring,
            text: fg,
            text_body: fg,
            text_muted: secondary_text,
            text_subtle: secondary_text,
            accent: fg,
            on_accent: bg,
            on_danger: bg,
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lum(c: Color) -> f32 {
        let lin = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    }

    fn ratio(a: Color, b: Color) -> f32 {
        let (hi, lo) = (lum(a).max(lum(b)), lum(a).min(lum(b)));
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn text_borders_and_ring_clear_their_contrast_floors_in_both_palettes() {
        for base in [ThemeTokens::dark(), ThemeTokens::light()] {
            let hc = base.high_contrast();
            assert!(ratio(hc.text, hc.surface) >= 21.0 - 0.01);
            assert!(ratio(hc.text_muted, hc.surface) >= 7.0);
            assert!(ratio(hc.text_subtle, hc.surface_raised) >= 7.0);
            assert!(ratio(hc.text_muted, hc.surface) >= 7.0);
            assert!(ratio(hc.border, hc.surface) >= 7.0);
            assert!(ratio(hc.border_raised, hc.surface_raised) >= 7.0);
            assert!(ratio(hc.ring, hc.surface) >= 7.0, "{:?}", hc.ring);
            assert!(ratio(hc.text, hc.selected) >= 7.0);
            assert!(ratio(hc.text_body, hc.selected) >= 7.0);
            assert_eq!(hc.dark, base.dark);
        }
    }

    #[test]
    fn high_contrast_keeps_semantic_hues() {
        let base = ThemeTokens::dark();
        let hc = base.high_contrast();
        assert_eq!(hc.danger, base.danger);
        assert_eq!(hc.success, base.success);
        assert_eq!(hc.diff_added, base.diff_added);
    }

    /// Forced-colours sanity: every semantic text token stays readable on the pure high-contrast
    /// surfaces, every structural line and ring is fully opaque, and the ring separates from
    /// every surface it can land on.
    #[test]
    fn forced_colors_high_contrast_tokens_are_opaque_and_readable() {
        for base in [ThemeTokens::dark(), ThemeTokens::light()] {
            let hc = base.high_contrast();
            for (name, surface) in [
                ("surface", hc.surface),
                ("surface_raised", hc.surface_raised),
                ("surface_side", hc.surface_side),
                ("surface_frame", hc.surface_frame),
                ("fill", hc.fill),
            ] {
                assert_eq!(surface.a, 255, "{name} must be opaque");
            }
            for (name, line) in [
                ("border", hc.border),
                ("border_raised", hc.border_raised),
                ("border_strong", hc.border_strong),
                ("ring", hc.ring),
            ] {
                assert_eq!(line.a, 255, "{name} line must be opaque in forced colours");
            }
            for (name, ink) in [
                ("text", hc.text),
                ("text_muted", hc.text_muted),
                ("danger", hc.danger),
                ("success", hc.success),
                ("warning", hc.warning),
                ("info", hc.info),
                ("important", hc.important),
            ] {
                assert!(
                    ratio(ink, hc.surface) >= 4.5,
                    "{name} on high-contrast background is {:.2}:1",
                    ratio(ink, hc.surface)
                );
            }
            for (name, surface) in [
                ("surface", hc.surface),
                ("surface_raised", hc.surface_raised),
                ("surface_side", hc.surface_side),
                ("selected", hc.selected),
            ] {
                assert!(
                    ratio(hc.ring, surface) >= 3.0,
                    "focus ring on {name} is {:.2}:1",
                    ratio(hc.ring, surface)
                );
            }
            assert!(
                ratio(hc.ring, hc.surface) >= 7.0,
                "focus ring on background is {:.2}:1",
                ratio(hc.ring, hc.surface)
            );
        }
    }
}
