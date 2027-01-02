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

/// A press held on an empty point of `key` adds no layer and no edge over it.
fn press_paints_nothing(scene: &str, key: &str) {
    let root = lumen_common::testutil::short_temp_dir();
    let mut runtime = render(&root, scene, SIZE);
    if key == "browser.menu" {
        runtime.state_mut().browser_toggle_menu();
        runtime.frame(0.0);
    }
    let (x, y) = empty_point(&runtime, key);
    let painted = |runtime: &Runtime<State>| {
        let hit = runtime
            .scene()
            .hits
            .iter()
            .find(|hit| hit.key.as_deref() == Some(key));
        let rect = hit.expect("on screen").shape;
        let rects = &runtime.scene().rects;
        rects.iter().filter(|r| r.rect == rect).count()
    };
    let resting = painted(&runtime);
    runtime.pointer_move(x, y);
    runtime.pointer_down(x, y);
    runtime.frame(0.0);
    assert_eq!(runtime.pressed_key(), Some(key), "{scene}: {key} is held");
    // Every fade has ended by then.
    runtime.frame(1.0);
    assert_eq!(painted(&runtime), resting, "{scene}: {key} shows a press");
}

/// A point of `key` that no other press target covers.
fn empty_point(runtime: &Runtime<State>, key: &str) -> (f32, f32) {
    let hits = &runtime.scene().hits;
    let at = hits
        .iter()
        .position(|hit| hit.press && hit.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not on screen"));
    let rect = hits[at].rect;
    let inside = |r: Rect, x: f32, y: f32| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h;
    (1..40)
        .flat_map(|row| (1..40).map(move |column| (column as f32 / 40.0, row as f32 / 40.0)))
        .map(|(a, b)| (rect.x + rect.w * a, rect.y + rect.h * b))
        .find(|(x, y)| {
            hits.iter().enumerate().all(|(index, hit)| {
                index == at
                    || !(hit.press || hit.focusable)
                    || index < at
                    || !inside(hit.rect, *x, *y)
            })
        })
        .unwrap_or_else(|| panic!("{key} has no empty point"))
}

/// A press on a container moves the focus or keeps a menu open; it is no control, so it must not
/// flash the whole pane.
#[test]
fn a_press_on_a_container_paints_nothing() {
    for (scene, key) in [
        ("home", "chat.flow"),
        ("browser-live", "browser.panel"),
        ("browser-live", "browser.menu"),
        ("worker", "worker.sheet.panel"),
        ("browser-history", "browser.overlay.panel"),
        ("terminal-floating", "floating.drag"),
        ("confirm-delete", "confirm.scrim"),
        ("browser-reload-menu", "browser.reload.scrim"),
        ("context", "context.scrim"),
        ("app-menu", "appmenu.scrim"),
    ] {
        press_paints_nothing(scene, key);
    }
}
