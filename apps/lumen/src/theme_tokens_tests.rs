//! Unit tests for the design tokens: palette values, derived mixes and WCAG AA contrast.

use super::*;

#[test]
fn dark_light_tokens_match_palette() {
    let d = ThemeTokens::dark();
    let l = ThemeTokens::light();
    assert_eq!(d.background, Color::rgb(10, 10, 10));
    assert_eq!(d.foreground, Color::rgb(240, 240, 240));
    assert_eq!(d.card, Color::rgb(23, 23, 23));
    assert_eq!(d.worktree_sidebar, Color::rgb(42, 42, 42));
    assert_eq!(d.sidebar, Color::rgb(23, 23, 23));
    assert_eq!(d.accent, Color::rgb(64, 64, 64));
    assert_eq!(d.muted_foreground, Color::rgb(172, 172, 172));
    assert_eq!(l.background, Color::rgb(255, 255, 255));
    assert_eq!(l.foreground, Color::rgb(10, 10, 10));
    assert_eq!(l.worktree_sidebar, Color::rgb(245, 245, 245));
    assert_eq!(l.sidebar, Color::rgb(250, 250, 250));
    assert_eq!(d.chat_canvas, Color::rgb(21, 21, 21));
    assert_eq!(d.chat_composer_surface, Color::rgb(30, 30, 30));
    assert_eq!(d.chat_composer_border, Color::rgba(240, 240, 240, 23));
    assert_eq!(l.input, Color::rgb(0xe5, 0xe5, 0xe5));
}

fn luminance(color: Color) -> f32 {
    fn channel(value: u8) -> f32 {
        let c = value as f32 / 255.0;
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

#[test]
fn extra_palette_tokens_follow_the_palette() {
    let d = ThemeTokens::dark();
    let l = ThemeTokens::light();
    assert_eq!(d.ring, Color::rgb(0x73, 0x73, 0x73));
    assert_eq!(l.ring, Color::rgb(0xa1, 0xa1, 0xa1));
    assert_eq!(d.destructive_foreground, Color::rgb(0x45, 0x0a, 0x0a));
    assert_eq!(l.destructive_foreground, Color::rgb(0xff, 0xff, 0xff));
    assert_eq!(d.callout_important, Color::rgb(0xab, 0x7d, 0xf8));
    assert_eq!(l.callout_important, Color::rgb(0x82, 0x50, 0xdf));
    assert_eq!(d.editor_surface, Color::rgb(0x1e, 0x1e, 0x1e));
    assert_eq!(l.editor_surface, Color::rgb(0xff, 0xff, 0xff));
    assert_eq!(d.floating_border, Color::rgba(255, 255, 255, 36));
    assert_eq!(l.floating_border, Color::rgba(0, 0, 0, 36));
    assert_eq!(d.menu_separator, Color::rgba(255, 255, 255, 26));
    assert_eq!(l.menu_separator, Color::rgba(0, 0, 0, 18));
    assert_eq!(d.dialog_surface, Color::rgba(23, 23, 23, 245));
    assert_eq!(l.dialog_surface, Color::rgba(255, 255, 255, 245));
    assert_eq!(d.sidebar_accent, Color::rgb(0x26, 0x26, 0x26));
    assert_eq!(l.sidebar_accent, Color::rgb(0xf5, 0xf5, 0xf5));
    assert_eq!(d.sidebar_ring, Color::rgb(0x52, 0x52, 0x52));
    assert_eq!(l.sidebar_ring, Color::rgb(0xa1, 0xa1, 0xa1));
    assert_eq!(d.worktree_sidebar_ring, Color::rgb(0x73, 0x73, 0x73));
    assert_eq!(l.worktree_sidebar_ring, Color::rgb(0xa1, 0xa1, 0xa1));
    assert_eq!(d.tab_strip_divider, Color::rgba(255, 255, 255, 41));
    assert_eq!(l.tab_strip_divider, Color::rgb(0xe5, 0xe5, 0xe5));
    assert_eq!(d.chat_sheet, mix(d.foreground, d.chat_canvas, 3.0));
    assert_eq!(l.chat_sheet, l.chat_canvas);
    assert_eq!(
        d.chat_hint,
        mix(d.chat_foreground_faint, d.chat_canvas, 67.0)
    );
    assert_eq!(
        l.chat_hint,
        mix(l.chat_foreground_faint, l.chat_canvas, 72.0)
    );
    assert_eq!(d.chat_selection, mix(d.callout_note, d.chat_canvas, 40.0));
    assert_eq!(l.chat_selection, mix(l.callout_note, l.chat_canvas, 30.0));
    assert_eq!(d.search_match, Color::rgb(0xfa, 0xcc, 0x15));
    assert_eq!(l.search_match_active, Color::rgb(0xfb, 0x92, 0x3c));
    assert_eq!(d.diff_added_gutter, Color::rgba(0x81, 0xb8, 0x8b, 77));
    assert_eq!(l.diff_added_gutter, Color::rgba(0x58, 0x7c, 0x0c, 66));
    assert_eq!(d.diff_removed_emphasis, Color::rgba(0xc7, 0x4e, 0x39, 51));
    assert_eq!(l.diff_removed_emphasis, Color::rgba(0xad, 0x07, 0x07, 38));
}

#[test]
fn inline_code_border_flattens_over_the_chip_fill() {
    let d = ThemeTokens::dark();
    let l = ThemeTokens::light();
    // Dark: 6% fill #222222, then 8% foreground border over it -> #323232.
    assert_eq!(d.chat_inline_code_surface, Color::rgb(34, 34, 34));
    assert_eq!(d.chat_inline_code_border, Color::rgb(50, 50, 50));
    // Light: 4% fill #f5f5f5, then 9% foreground border over it -> #e0e0e0.
    assert_eq!(l.chat_inline_code_surface, Color::rgb(245, 245, 245));
    assert_eq!(l.chat_inline_code_border, Color::rgb(224, 224, 224));
}

#[test]
fn radius_scale_matches_the_token_steps() {
    assert_eq!(RADIUS_XS, 4.0);
    assert_eq!(RADIUS_SM, 6.0);
    assert_eq!(RADIUS_MD, 8.0);
    assert_eq!(RADIUS_LG, 10.0);
    assert_eq!(RADIUS_XL, 14.0);
    assert_eq!(RADIUS_2XL, 18.0);
    assert_eq!(SHELL_CARD_RADIUS, RADIUS_MD);
    assert_eq!(COMPOSER_FIELD_RADIUS, RADIUS_XL);
}

#[test]
fn geometry_and_mode_switch() {
    assert_eq!(APP_HEADER_H, 36.0);
    assert_eq!(STATUS_H, 24.0);
    assert_eq!(PILL_H, 26.0);
    assert_eq!(CHAT_MAX_WIDTH, 736.0);
    set_dark(false);
    assert!(!is_dark());
    assert_eq!(tokens().background, Color::rgb(255, 255, 255));
    set_dark(true);
    assert_eq!(tokens().background, Color::rgb(10, 10, 10));
}
