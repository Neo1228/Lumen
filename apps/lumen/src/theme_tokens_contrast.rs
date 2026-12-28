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
            background: bg,
            foreground: fg,
            card: bg,
            popover: bg,
            popover_foreground: fg,
            panel_surface: bg,
            panel_border: fg,
            menu_border: fg,
            primary: fg,
            primary_foreground: bg,
            secondary: bg,
            secondary_foreground: fg,
            muted_foreground: secondary_text,
            accent: selection,
            accent_foreground: fg,
            border: fg,
            input: fg,
            ring,
            destructive_foreground: bg,
            sidebar: bg,
            sidebar_foreground: fg,
            sidebar_border: fg,
            sidebar_accent: selection,
            sidebar_ring: ring,
            editor_surface: bg,
            floating_border: fg,
            menu_separator: fg,
            dialog_surface: bg,
            worktree_sidebar: bg,
            worktree_sidebar_foreground: fg,
            worktree_sidebar_accent: selection,
            worktree_sidebar_accent_foreground: fg,
            worktree_sidebar_border: fg,
            worktree_sidebar_ring: ring,
            worktree_sidebar_section_divider: fg,
            shell_frame: fg,
            split_divider: fg,
            split_divider_hover: ring,
            control_off: secondary_text,
            tab_hover: selection,
            tab_inactive_foreground: secondary_text,
            tab_active_foreground: fg,
            tab_strip_divider: fg,
            explorer_selected: selection,
            explorer_hover: mix(selection, bg, 60.0),
            chat_canvas: bg,
            chat_sheet: bg,
            chat_foreground: fg,
            chat_foreground_strong: fg,
            chat_foreground_faint: secondary_text,
            chat_hint: secondary_text,
            chat_selection: selection,
            chat_user_surface: bg,
            chat_user_border: fg,
            chat_code_surface: bg,
            chat_code_foreground: fg,
            chat_code_border: fg,
            chat_inline_code_surface: bg,
            chat_inline_code_border: fg,
            chat_composer_surface: bg,
            chat_composer_border: fg,
            chat_focus_ring: ring,
            terminal_background: bg,
            terminal_foreground: fg,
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
            assert!(ratio(hc.foreground, hc.background) >= 21.0 - 0.01);
            assert!(ratio(hc.muted_foreground, hc.background) >= 7.0);
            assert!(ratio(hc.chat_hint, hc.chat_composer_surface) >= 7.0);
            assert!(ratio(hc.tab_inactive_foreground, hc.background) >= 7.0);
            assert!(ratio(hc.border, hc.background) >= 7.0);
            assert!(ratio(hc.panel_border, hc.card) >= 7.0);
            assert!(ratio(hc.ring, hc.background) >= 7.0, "{:?}", hc.ring);
            assert!(ratio(hc.accent_foreground, hc.accent) >= 7.0);
            assert!(ratio(hc.chat_foreground, hc.chat_selection) >= 7.0);
            assert_eq!(hc.dark, base.dark);
        }
    }

    #[test]
    fn high_contrast_keeps_semantic_hues() {
        let base = ThemeTokens::dark();
        let hc = base.high_contrast();
        assert_eq!(hc.destructive, base.destructive);
        assert_eq!(hc.success, base.success);
        assert_eq!(hc.diff_added_background, base.diff_added_background);
    }

    /// Forced-colours sanity: every semantic text token stays readable on the pure high-contrast
    /// surfaces, every structural line and ring is fully opaque, and the ring separates from
    /// every surface it can land on.
    #[test]
    fn forced_colors_high_contrast_tokens_are_opaque_and_readable() {
        for base in [ThemeTokens::dark(), ThemeTokens::light()] {
            let hc = base.high_contrast();
            for (name, surface) in [
                ("background", hc.background),
                ("card", hc.card),
                ("popover", hc.popover),
                ("sidebar", hc.sidebar),
                ("worktree_sidebar", hc.worktree_sidebar),
                ("dialog_surface", hc.dialog_surface),
                ("editor_surface", hc.editor_surface),
            ] {
                assert_eq!(surface.a, 255, "{name} must be opaque");
            }
            for (name, line) in [
                ("border", hc.border),
                ("panel_border", hc.panel_border),
                ("menu_border", hc.menu_border),
                ("input", hc.input),
                ("ring", hc.ring),
                ("chat_focus_ring", hc.chat_focus_ring),
                ("split_divider", hc.split_divider),
                ("tab_strip_divider", hc.tab_strip_divider),
            ] {
                assert_eq!(line.a, 255, "{name} line must be opaque in forced colours");
            }
            for (name, ink) in [
                ("foreground", hc.foreground),
                ("muted_foreground", hc.muted_foreground),
                ("destructive", hc.destructive),
                ("success", hc.success),
                ("warning_text", hc.warning_text),
                ("callout_note", hc.callout_note),
                ("callout_important", hc.callout_important),
                ("chat_unread", hc.chat_unread),
            ] {
                assert!(
                    ratio(ink, hc.background) >= 4.5,
                    "{name} on high-contrast background is {:.2}:1",
                    ratio(ink, hc.background)
                );
            }
            for (name, surface) in [
                ("background", hc.background),
                ("card", hc.card),
                ("sidebar", hc.sidebar),
                ("selection", hc.chat_selection),
            ] {
                assert!(
                    ratio(hc.ring, surface) >= 3.0,
                    "focus ring on {name} is {:.2}:1",
                    ratio(hc.ring, surface)
                );
            }
            assert!(
                ratio(hc.ring, hc.background) >= 7.0,
                "focus ring on background is {:.2}:1",
                ratio(hc.ring, hc.background)
            );
        }
    }
}
