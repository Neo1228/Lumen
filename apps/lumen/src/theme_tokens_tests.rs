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
    assert!(contrast(d.warning_text, d.worktree_sidebar) >= 4.5);
    assert!(contrast(l.warning_text, l.background) >= 4.5);
    assert!(contrast(d.muted_foreground, d.background) >= 4.5);
    assert!(contrast(l.muted_foreground, l.background) >= 4.5);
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
        let hover = mix(theme.foreground, theme.success, 15.0);
        let danger_rest = if theme.dark {
            over(
                Color::rgba(
                    theme.destructive.r,
                    theme.destructive.g,
                    theme.destructive.b,
                    153,
                ),
                theme.panel_surface,
            )
        } else {
            theme.destructive
        };
        let danger_hover = over(
            Color::rgba(
                theme.destructive.r,
                theme.destructive.g,
                theme.destructive.b,
                230,
            ),
            theme.panel_surface,
        );
        let fills = [
            ("success", theme.success, [white, black]),
            ("success hover", hover, [white, black]),
            ("merged", theme.callout_important, [white, black]),
            ("closed", theme.destructive, [white, black]),
            (
                "danger rest",
                danger_rest,
                [white, theme.destructive_foreground],
            ),
            (
                "danger hover",
                danger_hover,
                [white, theme.destructive_foreground],
            ),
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
            ("background", theme.background),
            ("card", theme.card),
            ("sidebar", theme.worktree_sidebar),
            ("popover", Material::Popover.fill()),
            ("sheet", Material::Sheet.fill()),
            ("panel", theme.panel_surface),
        ] {
            for (state, fill) in [
                ("rest", bg),
                ("hover", over(tint, over(state_hover(), bg))),
                ("selected", over(tint, over(state_selected(), bg))),
            ] {
                for (ink, fg) in [
                    ("foreground", theme.foreground),
                    ("muted", theme.muted_foreground),
                ] {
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

/// Every UI text pair in both appearances meets WCAG AA (4.5:1).
///
/// Syntax-highlighting colours are excluded: they follow the editor palette rather than
/// the interface ink. Focus rings and low-emphasis borders are non-text cues; the
/// structural split dividers are checked separately at 3:1.
#[test]
fn text_token_pairs_meet_wcag_aa() {
    for (label, theme) in [
        ("dark", ThemeTokens::dark()),
        ("light", ThemeTokens::light()),
    ] {
        let surfaces = [
            ("background", theme.background),
            ("card", theme.card),
            ("popover", theme.popover),
            ("sidebar", theme.sidebar),
            ("worktree_sidebar", theme.worktree_sidebar),
            ("panel_surface", theme.panel_surface),
            ("editor_surface", theme.editor_surface),
        ];
        for (surface, bg) in surfaces {
            assert_text_aa(
                &format!("{label}: foreground on {surface}"),
                theme.foreground,
                bg,
            );
            assert_text_aa(
                &format!("{label}: muted_foreground on {surface}"),
                theme.muted_foreground,
                bg,
            );
            assert_text_aa(
                &format!("{label}: destructive on {surface}"),
                theme.destructive,
                bg,
            );
            assert_text_aa(&format!("{label}: success on {surface}"), theme.success, bg);
            assert_text_aa(
                &format!("{label}: warning_text on {surface}"),
                theme.warning_text,
                bg,
            );
            assert_text_aa(
                &format!("{label}: callout_note on {surface}"),
                theme.callout_note,
                bg,
            );
            assert_text_aa(
                &format!("{label}: callout_important on {surface}"),
                theme.callout_important,
                bg,
            );
        }
        // Selected and hovered fills carry neutral text and ink; status colours stay on
        // plain surfaces (resting rows and badges), not on accent fills.
        for (surface, bg) in [
            ("accent", theme.accent),
            ("worktree_sidebar_accent", theme.worktree_sidebar_accent),
        ] {
            assert_text_aa(
                &format!("{label}: foreground on {surface}"),
                theme.foreground,
                bg,
            );
            assert_text_aa(
                &format!("{label}: muted_foreground on {surface}"),
                theme.muted_foreground,
                bg,
            );
        }
        // Ink on filled controls.
        assert_text_aa(
            &format!("{label}: primary ink"),
            theme.primary_foreground,
            theme.primary,
        );
        assert_text_aa(
            &format!("{label}: secondary ink"),
            theme.secondary_foreground,
            theme.secondary,
        );
        assert_text_aa(
            &format!("{label}: accent ink"),
            theme.accent_foreground,
            theme.accent,
        );
        assert_text_aa(
            &format!("{label}: destructive ink"),
            theme.destructive_foreground,
            theme.destructive,
        );
        assert_text_aa(
            &format!("{label}: popover ink"),
            theme.popover_foreground,
            theme.popover,
        );
        assert_text_aa(
            &format!("{label}: sidebar ink"),
            theme.sidebar_foreground,
            theme.sidebar,
        );
        assert_text_aa(
            &format!("{label}: sidebar-accent ink"),
            theme.worktree_sidebar_accent_foreground,
            theme.worktree_sidebar_accent,
        );
        // Tab strip labels over the strip and over the active pill.
        for (surface, base) in [
            ("background", theme.background),
            ("card", theme.card),
            ("sidebar", theme.sidebar),
            ("worktree_sidebar", theme.worktree_sidebar),
        ] {
            assert_text_aa(
                &format!("{label}: inactive tab on {surface}"),
                theme.tab_inactive_foreground,
                base,
            );
            assert_text_aa(
                &format!("{label}: active tab on {surface}"),
                theme.tab_active_foreground,
                tab_active_over(base),
            );
        }
        // Chat transcript text on the canvas, user bubbles and code cards.
        for (surface, bg) in [
            ("chat_canvas", theme.chat_canvas),
            ("chat_user_surface", theme.chat_user_surface),
            ("chat_code_surface", theme.chat_code_surface),
            ("chat_inline_code_surface", theme.chat_inline_code_surface),
        ] {
            assert_text_aa(
                &format!("{label}: chat_foreground on {surface}"),
                theme.chat_foreground,
                bg,
            );
            assert_text_aa(
                &format!("{label}: chat_foreground_strong on {surface}"),
                theme.chat_foreground_strong,
                bg,
            );
            assert_text_aa(
                &format!("{label}: chat_foreground_faint on {surface}"),
                theme.chat_foreground_faint,
                bg,
            );
        }
        assert_text_aa(
            &format!("{label}: code text"),
            theme.chat_code_foreground,
            theme.chat_code_surface,
        );
        assert_text_aa(
            &format!("{label}: chat on composer"),
            theme.chat_foreground,
            theme.chat_composer_surface,
        );
        // The composer's idle hint is a placeholder, held to the 3:1 non-text/placeholder floor.
        let hint = contrast(theme.chat_hint, theme.chat_composer_surface);
        assert!(
            hint >= 3.0,
            "{label}: chat_hint contrast {hint:.2}:1 below 3:1"
        );
        // Split dividers must stay visible on the pane surface at 3:1.
        for (name, color) in [
            ("split_divider", theme.split_divider),
            ("split_divider_hover", theme.split_divider_hover),
        ] {
            let ratio = contrast(color, theme.card);
            assert!(
                ratio >= 3.0,
                "{label}: {name} contrast {ratio:.2}:1 below 3:1"
            );
        }
    }
}
