//! Unit tests for the design tokens: palette values, derived mixes and WCAG AA contrast.

use super::*;

fn luminance(color: Color) -> f32 {
    fn channel(value: u8) -> f32 {
        let c = f32::from(value) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

fn contrast(a: Color, b: Color) -> f32 {
    let la = luminance(a);
    let lb = luminance(b);
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[test]
fn warning_text_and_muted_text_meet_contrast() {
    let d = ThemeTokens::dark();
    let l = ThemeTokens::light();
    assert!(contrast(d.warning, d.surface_frame) >= 4.5);
    assert!(contrast(l.warning, l.surface) >= 4.5);
    assert!(contrast(d.text_muted, d.surface) >= 4.5);
    assert!(contrast(l.text_muted, l.surface) >= 4.5);
}

/// State fills (PR state pill, merge button, danger button rest and hover) carry the ink that
/// `readable_ink` picks, which clears 4.5:1 in dark, light and both high-contrast sets.
#[test]
fn state_fill_inks_meet_wcag_aa() {
    let white = Color::rgb(255, 255, 255);
    let black = Color::rgb(0, 0, 0);
    for theme in [
        ThemeTokens::dark(),
        ThemeTokens::light(),
        ThemeTokens::dark().high_contrast(),
        ThemeTokens::light().high_contrast(),
    ] {
        let hover = mix(theme.text, theme.success, 15.0);
        let danger_rest = if theme.dark {
            over(
                Color::rgba(theme.danger.r, theme.danger.g, theme.danger.b, 153),
                theme.surface_raised,
            )
        } else {
            theme.danger
        };
        let danger_hover = over(
            Color::rgba(theme.danger.r, theme.danger.g, theme.danger.b, 230),
            theme.surface_raised,
        );
        let fills = [
            ("success", theme.success, [white, black]),
            ("success hover", hover, [white, black]),
            ("merged", theme.important, [white, black]),
            ("closed", theme.danger, [white, black]),
            ("danger rest", danger_rest, [white, theme.on_danger]),
            ("danger hover", danger_hover, [white, theme.on_danger]),
        ];
        for (name, fill, inks) in fills {
            let ink = readable_ink(fill, &inks);
            assert_text_aa(name, ink, fill);
        }
    }
}

/// `wash` composited over the opaque `surface`.
fn over(wash: Color, surface: Color) -> Color {
    let a = f32::from(wash.a) / 255.0;
    let ch = |fg: u8, bg: u8| (f32::from(fg) * a + f32::from(bg) * (1.0 - a)).round() as u8;
    Color::rgb(
        ch(wash.r, surface.r),
        ch(wash.g, surface.g),
        ch(wash.b, surface.b),
    )
}

/// Body and secondary text stay at AA on a hovered and on a selected row, on every surface a list
/// sits on, with the runtime's own hover tint on top, in all four token sets. Popover and sheet
/// materials carry the same floor.
#[test]
fn state_and_material_fills_keep_text_at_aa() {
    for (dark, high) in [(true, false), (false, false), (true, true), (false, true)] {
        set_dark(dark);
        set_high_contrast(high);
        let theme = tokens();
        let tint = if dark {
            Color::rgba(255, 255, 255, 8)
        } else {
            Color::rgba(0, 0, 0, 8)
        };
        let label = format!("dark={dark} high={high}");
        for (surface, bg) in [
            ("surface", theme.surface),
            ("surface_side", theme.surface_side),
            ("surface_frame", theme.surface_frame),
            ("popover", Material::Popover.fill()),
            ("sheet", Material::Sheet.fill()),
        ] {
            for (state, fill) in [
                ("rest", bg),
                ("hover", over(tint, over(state_hover(), bg))),
                ("selected", over(tint, over(state_selected(), bg))),
            ] {
                for (ink, fg) in [("foreground", theme.text), ("muted", theme.text_muted)] {
                    assert_text_aa(&format!("{label} {surface} {state} {ink}"), fg, fill);
                }
            }
        }
    }
    set_dark(true);
    set_high_contrast(false);
}

#[test]
fn a_disabled_colour_is_half_as_opaque_and_only_scrims_are_translucent() {
    assert_eq!(
        disabled(Color::rgb(10, 20, 30)),
        Color::rgba(10, 20, 30, 127)
    );
    for material in [
        Material::ModalScrim,
        Material::SheetScrim,
        Material::MenuScrim,
    ] {
        assert!(material.alpha() < 255);
    }
    for material in [Material::Popover, Material::Sheet] {
        assert_eq!(material.fill().a, 255);
    }
}

/// Every text token cleared 4.5:1 against each surface it is painted on.
fn assert_text_aa(name: &str, fg: Color, bg: Color) {
    let ratio = contrast(fg, bg);
    assert!(
        ratio >= 4.5,
        "{name}: {fg:?} on {bg:?} is {ratio:.2}:1, below 4.5:1"
    );
}

#[path = "theme_tokens_pairs_tests.rs"]
mod pairs;
