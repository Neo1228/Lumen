//! Contrast rules: text, marks and destructive actions stay readable.

use super::rule_support::{WINDOW, composite, fresh_state, overlaps, render_in, scene_sized};
use super::*;
use crate::state::plugin_ui::ButtonVariant as PluginVariant;
use crate::theme_tokens::contrast_ratio;
use crate::theme_tokens::set_dark;
use crate::theme_tokens::tokens;
use crate::view::image_lightbox::ON_SCRIM;
use crate::view::image_lightbox::ON_SCRIM_MUTED;
use crate::view::image_lightbox::SCRIM_A;
use crate::view::theme::over;
use crate::view::theme::sidebar_surface;
use lumen_framework::Color;
use lumen_i18n::Language;

#[test]
fn the_control_that_stops_a_run_is_labelled_and_apart_from_the_answers() {
    for name in ["approval", "approval-diff", "agent-question"] {
        let (_dir, runtime) = scene_sized(name, WINDOW);
        let text = runtime.tree_text();
        let stop = tree_rect(text, "key=approval.cancel ");
        assert!(stop.2 >= 24.0 && stop.3 >= 24.0, "{name}: target {stop:?}");
        assert!(text.contains("\"Stop run\""), "{name}: no label");
        for line in text.lines().filter(|line| {
            line.contains("key=approval.approve.") || line.contains("key=approval.deny.")
        }) {
            let answer = tree_rect(line, "key=");
            assert!(!overlaps(stop, answer), "{name}: {stop:?} over {answer:?}");
        }
    }
}

#[test]
fn find_marks_leave_the_text_readable_in_both_themes() {
    for dark in [true, false] {
        set_dark(dark);
        for active in [true, false] {
            let fill = crate::view::chat::select::find_fill(active);
            assert!(fill.a <= 0x40, "the highlighter paints over the glyphs");
            // The highlighter covers the glyphs and their background alike.
            let ink = composite(fill, tokens().foreground);
            let paper = composite(fill, tokens().background);
            let ratio = contrast_ratio(ink, paper);
            assert!(ratio >= 4.5, "dark={dark} active={active}: {ratio}");
        }
    }
    set_dark(true);
}

#[test]
fn an_unchecked_box_and_the_sidebar_labels_meet_their_contrast() {
    for dark in [true, false] {
        set_dark(dark);
        let t = tokens();
        let edge = composite(
            crate::view::theme::wash(t.muted_foreground, 194),
            t.background,
        );
        let ratio = contrast_ratio(edge, t.background);
        assert!(ratio >= 3.0, "checkbox edge, dark={dark}: {ratio}");
        let label = contrast_ratio(t.muted_foreground, sidebar_surface());
        assert!(label >= 4.5, "sidebar label, dark={dark}: {label}");
    }
    set_dark(true);
}

#[test]
fn lightbox_controls_read_on_the_scrim_in_both_themes() {
    for dark in [true, false] {
        set_dark(dark);
        // The brightest thing the scrim can sit on.
        let surface = over(Color::rgba(0, 0, 0, SCRIM_A), Color::rgb(255, 255, 255));
        for ink in [ON_SCRIM, ON_SCRIM_MUTED] {
            let ratio = contrast_ratio(ink, surface);
            assert!(ratio >= 4.5, "dark={dark}: {ratio}");
        }
    }
    set_dark(true);
}

#[test]
fn deleting_a_quick_command_is_drawn_as_destructive() {
    let root = lumen_common::testutil::short_temp_dir();
    let runtime = render_in(fresh_state(&root, Language::En), "quick-delete");
    let destructive = t().destructive;
    let scene = runtime.scene();
    let button = scene
        .hits
        .iter()
        .find(|hit| hit.key.as_deref() == Some("quick.delete.confirm"))
        .expect("confirm button");
    assert!(
        scene
            .rects
            .iter()
            .any(|rect| rect.rect == button.rect && rect.fill == destructive)
    );
}

#[test]
fn filled_plugin_buttons_keep_a_readable_label() {
    for dark in [true, false] {
        set_dark(dark);
        for (variant, hovered) in [
            (PluginVariant::Primary, false),
            (PluginVariant::Primary, true),
            (PluginVariant::Danger, false),
            (PluginVariant::Danger, true),
            (PluginVariant::Secondary, false),
            (PluginVariant::Secondary, true),
        ] {
            let (fill, ink, _) = crate::view::plugin_page::button_colors(variant, hovered);
            let surface = over(fill, t().background);
            let ratio = contrast_ratio(ink, surface);
            assert!(
                ratio >= 4.5,
                "{variant:?} hovered={hovered} dark={dark}: {ratio}"
            );
        }
    }
    set_dark(true);
}
