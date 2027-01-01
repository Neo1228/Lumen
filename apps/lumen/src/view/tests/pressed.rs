//! A held button and a held row show it: an edge at 3:1 to their own fill, in both themes.

use super::rule_support::{SIZE, composite, render};
use super::*;
use lumen_framework::{Rect, contrast_ratio};

/// Everything painted under the middle of the left edge of `rect`, composited, without the edge.
fn fill_under(runtime: &Runtime<State>, rect: Rect) -> Color {
    let (x, y) = (rect.x + 3.0, rect.y + rect.h * 0.5);
    let mut rects: Vec<_> = runtime
        .scene()
        .rects
        .iter()
        .filter(|r| r.fill.a > 0)
        .filter(|r| {
            x >= r.rect.x && x < r.rect.x + r.rect.w && y >= r.rect.y && y < r.rect.y + r.rect.h
        })
        .collect();
    rects.sort_by_key(|r| r.layer);
    rects
        .iter()
        .fold(runtime.theme().bg, |below, r| composite(r.fill, below))
}

#[test]
fn a_held_button_and_a_held_row_have_an_edge_at_three_to_one() {
    let root = lumen_common::testutil::short_temp_dir();
    for scene in [
        "pressed-button",
        "light-pressed-button",
        "pressed-row",
        "light-pressed-row",
    ] {
        let runtime = render(&root, scene, SIZE);
        let key = runtime.pressed_key().expect("a held element").to_owned();
        let rect = runtime.presented(&key).expect("it is on screen");
        let edge = runtime
            .scene()
            .rects
            .iter()
            .rev()
            .find(|r| r.rect == rect && r.fill.a == 0 && r.border_width >= 1.0)
            .unwrap_or_else(|| panic!("{scene}: no edge around {key}"))
            .border_color;
        assert_eq!(edge.a, 255, "{scene}: the press has landed");
        let ratio = contrast_ratio(edge, fill_under(&runtime, rect));
        assert!(ratio >= 3.0, "{scene}: {ratio:.2}:1");
    }
}
