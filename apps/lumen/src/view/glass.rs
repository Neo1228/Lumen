//! Translucent window chrome. While the window host runs the blurred, transparent window
//! (`State::window_glass_active`), the surfaces around the panes (frame, rail, sidebar, status
//! bar) are painted with alpha so the blurred desktop shows through. Chat, editor, terminal and
//! pages keep their opaque fills, and no text colour changes, so contrast never depends on what
//! is behind the window.

use crate::view::theme::wash;
use std::cell::Cell;

use crate::view::prelude::*;

/// Opacity of a chrome surface in the dark theme (0..=255). 232 keeps muted sidebar text at 4.5:1
/// even over a white desktop.
pub(in crate::view) const GLASS_ALPHA_DARK: u8 = 232;
/// Opacity of a chrome surface in the light theme (0..=255). 244 keeps muted sidebar text at
/// 4.5:1 even over a black desktop.
pub(in crate::view) const GLASS_ALPHA_LIGHT: u8 = 244;

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

/// Set once per view build from `State::window_glass_active`. High contrast keeps every
/// surface opaque so the desktop behind the window never lowers text contrast.
pub(in crate::view) fn set_active(active: bool) {
    let opaque = active && !crate::theme_tokens::high_contrast();
    ACTIVE.with(|cell| cell.set(opaque));
}

fn active() -> bool {
    ACTIVE.with(Cell::get)
}

/// The window's base fill: `color` normally, translucent over the blurred desktop while the
/// glass window is active. Everything painted on it (rail, sidebar, status bar) shares this one
/// layer, so the tint never stacks.
pub(in crate::view) fn root(color: Color) -> Color {
    if !active() || crate::theme_tokens::high_contrast() {
        return color;
    }
    let alpha = if crate::theme_tokens::is_dark() {
        GLASS_ALPHA_DARK
    } else {
        GLASS_ALPHA_LIGHT
    };
    wash(color, alpha)
}

/// A chrome fill that sits on the window's base fill: unchanged normally, clear while the glass
/// window is active (the base layer already carries the tint).
pub(in crate::view) fn chrome(color: Color) -> Color {
    if active() && !crate::theme_tokens::high_contrast() {
        Color::TRANSPARENT
    } else {
        color
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme_tokens::{set_dark, tokens};

    fn linear(channel: u8) -> f64 {
        let c = f64::from(channel) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(rgb: (f64, f64, f64)) -> f64 {
        let l = |v: f64| linear(v.round().clamp(0.0, 255.0) as u8);
        0.2126 * l(rgb.0) + 0.7152 * l(rgb.1) + 0.0722 * l(rgb.2)
    }

    fn contrast(a: f64, b: f64) -> f64 {
        let (hi, lo) = if a > b { (a, b) } else { (b, a) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// The chrome colour composited over a backdrop of one grey level.
    fn over_backdrop(fill: Color, alpha: u8, backdrop: f64) -> (f64, f64, f64) {
        let a = f64::from(alpha) / 255.0;
        let mix = |c: u8| f64::from(c) * a + backdrop * (1.0 - a);
        (mix(fill.r), mix(fill.g), mix(fill.b))
    }

    fn contrast_on(text: Color, fill: Color, alpha: u8, backdrop: f64) -> f64 {
        let bg = over_backdrop(fill, alpha, backdrop);
        contrast(
            luminance((f64::from(text.r), f64::from(text.g), f64::from(text.b))),
            luminance(bg),
        )
    }

    /// Worst case for a dark chrome is a white desktop behind it, for a light chrome a black one:
    /// sidebar text must keep the contrast it has on the opaque surface, less one step.
    #[test]
    fn sidebar_text_stays_legible_over_the_worst_backdrop() {
        for (dark, alpha, worst) in [
            (true, GLASS_ALPHA_DARK, 255.0),
            (false, GLASS_ALPHA_LIGHT, 0.0),
        ] {
            set_dark(dark);
            let t = tokens();
            let fill = t.worktree_sidebar;
            for (name, text) in [
                ("sidebar foreground", t.worktree_sidebar_foreground),
                ("muted foreground", t.muted_foreground),
            ] {
                let opaque = contrast_on(text, fill, 255, worst);
                let glass = contrast_on(text, fill, alpha, worst);
                let floor: f64 = if name == "sidebar foreground" {
                    7.0
                } else {
                    4.5
                };
                assert!(
                    glass >= floor.min(opaque - 0.5),
                    "{name} (dark={dark}): {glass:.2}:1 on glass vs {opaque:.2}:1 opaque, floor {floor}"
                );
            }
        }
        set_dark(true);
    }

    #[test]
    fn chrome_fills_are_unchanged_unless_the_glass_window_is_active() {
        set_dark(true);
        let fill = Color::rgb(30, 31, 34);
        set_active(false);
        assert_eq!(root(fill), fill);
        assert_eq!(chrome(fill), fill);
        set_active(true);
        let glass = root(fill);
        assert_eq!((glass.r, glass.g, glass.b), (30, 31, 34));
        assert_eq!(glass.a, GLASS_ALPHA_DARK);
        assert_eq!(
            chrome(fill),
            Color::TRANSPARENT,
            "nested fills must not stack the tint"
        );
        set_dark(false);
        assert_eq!(root(fill).a, GLASS_ALPHA_LIGHT);
        set_active(false);
        set_dark(true);
    }

    #[test]
    fn high_contrast_keeps_every_chrome_surface_opaque() {
        set_dark(true);
        crate::theme_tokens::set_high_contrast(true);
        let fill = Color::rgb(30, 31, 34);
        set_active(true);
        assert_eq!(
            root(fill),
            fill,
            "high contrast must not blur behind chrome"
        );
        assert_eq!(
            chrome(fill),
            fill,
            "high contrast must not clear nested fills"
        );
        set_dark(false);
        assert_eq!(root(fill), fill);
        set_active(false);
        crate::theme_tokens::set_high_contrast(false);
        set_dark(true);
    }
}
