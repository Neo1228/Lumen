//! Painted-scene fingerprint (idle frame skipping) and device-pixel snapping.

#![allow(clippy::unwrap_used, reason = "tests unwrap")]

use crate::el::{El, col, el, text};
use crate::geometry::{Color, Rect};
use crate::runtime::{Cx, Env, Runtime};
use crate::scene::{RectPrimitive, Scene};

#[derive(Default)]
struct App {
    label: &'static str,
    ticks: u32,
}

fn view(state: &App, _: &mut Cx<App>) -> El {
    col().w_full().h_full().child(
        el().key("button")
            .role("button")
            .focusable(true)
            .size_px(80.0, 30.0)
            .on_press(|s: &mut App| s.ticks += 1)
            .child(text(state.label)),
    )
}

fn runtime() -> Runtime<App> {
    let mut rt = Runtime::new(
        App {
            label: "run",
            ticks: 0,
        },
        view,
        (200.0, 100.0),
        Env::default(),
    );
    rt.frame(0.0);
    rt
}

#[test]
fn a_rebuild_that_paints_the_same_keeps_the_hash() {
    let mut rt = runtime();
    let (revision, hash) = (rt.scene_revision(), rt.render_hash());
    // What an app's `on_tick` does every frame: dirty without a visible change.
    for _ in 0..5 {
        rt.mark_dirty();
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.scene_revision() > revision, "the scene was rebuilt");
    assert_eq!(rt.render_hash(), hash, "but nothing painted differs");
}

#[test]
fn hover_text_and_focus_change_the_hash_and_undoing_restores_it() {
    let mut rt = runtime();
    let rest = rt.render_hash();
    rt.pointer_move(10.0, 10.0);
    rt.frame(0.0);
    let hovered = rt.render_hash();
    assert_ne!(hovered, rest, "hover tint is painted");
    rt.pointer_move(190.0, 90.0);
    rt.frame(0.0);
    assert_eq!(rt.render_hash(), rest);

    rt.state_mut().label = "stop";
    rt.frame(0.0);
    assert_ne!(rt.render_hash(), rest, "text changed");
    rt.state_mut().label = "run";
    rt.frame(0.0);
    assert_eq!(rt.render_hash(), rest);

    rt.focus_next();
    rt.frame(0.0);
    assert_ne!(rt.render_hash(), rest, "focus ring is painted");
}

fn bordered() -> Scene {
    let mut scene = Scene::default();
    scene.rects.push(
        RectPrimitive::new(Rect::new(10.3, 20.6, 100.2, 30.4), Color::rgb(10, 10, 10))
            .with_border(1.0, Color::rgb(200, 200, 200)),
    );
    scene
}

#[test]
fn fractional_scales_put_edges_and_one_pixel_borders_on_device_pixels() {
    for factor in [1.25_f32, 1.5, 1.75, 2.5] {
        let scaled = bordered().scaled_for_render(factor);
        let rect = &scaled.rects[0];
        for edge in [
            rect.rect.x,
            rect.rect.y,
            rect.rect.right(),
            rect.rect.bottom(),
        ] {
            assert_eq!(edge, edge.round(), "{factor}x edge {edge}");
        }
        assert_eq!(rect.border_width, rect.border_width.round());
        assert!(
            rect.border_width >= 1.0,
            "a 1px border never vanishes at {factor}x"
        );
    }
    assert_eq!(
        bordered().scaled_for_render(1.25).rects[0].border_width,
        1.0
    );
    assert_eq!(bordered().scaled_for_render(1.5).rects[0].border_width, 2.0);
}

#[test]
fn whole_scales_keep_exact_geometry() {
    let rect = bordered().scaled_for_render(2.0).rects[0].clone();
    assert_eq!(rect.rect.x, 20.6);
    assert_eq!(rect.border_width, 2.0);
    let one = bordered().scaled_for_render(1.0).rects[0].clone();
    assert_eq!(one.rect.x, 10.3);
}

#[test]
fn a_tiny_rect_stays_visible_when_snapped() {
    let mut scene = Scene::default();
    scene.rects.push(RectPrimitive::new(
        Rect::new(5.1, 5.1, 0.2, 1.0),
        Color::rgb(1, 1, 1),
    ));
    let rect = scene.scaled_for_render(1.5).rects[0].rect;
    assert!(rect.w >= 1.0 && rect.h >= 1.0);
}
