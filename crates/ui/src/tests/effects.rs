//! Motion effects: skeleton sweep, Tailwind pulse curve, keyframed flashes, collapsible height
//! reveal, and transforms composed with enter motion (shimmer band inside an entering element).

#![allow(clippy::unwrap_used, reason = "tests unwrap")]

use crate::el::{El, col, el};
use crate::geometry::{Color, Rect};
use crate::runtime::{Cx, Env, Flash, Runtime};

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

// ---- skeleton shimmer sweep ----

#[test]
fn sweep_strip_edges_land_on_device_pixels() {
    struct Bar;
    fn view(_: &Bar, _: &mut Cx<Bar>) -> El {
        col().w_full().h_full().child(
            el().size_px(34.75, 12.0)
                .absolute(20.0, 30.0)
                .fill(Color::rgb(40, 40, 40))
                .sweep(Color::rgb(80, 80, 80)),
        )
    }
    for scale in [1.0, 2.0] {
        let env = Env {
            scale,
            ..Env::default()
        };
        let mut rt = Runtime::new(Bar, view, (200.0, 100.0), env);
        for dt in [0.0, 0.1, 0.23, 0.4] {
            rt.frame(dt);
            let sweep = rt.scene().sweeps[0];
            let first = sweep.first as usize;
            for strip in &rt.scene().rects[first..first + crate::SWEEP_LAYERS] {
                for edge in [strip.rect.x, strip.rect.x + strip.rect.w] {
                    let device = edge * scale;
                    assert!(near(device, device.round()), "scale {scale}: edge {edge}");
                }
            }
        }
    }
}

// ---- Tailwind animate-pulse ----

// ---- worker dock dot wave ----

// ---- keyframed flashes ----

/// Non-`Copy` view state: whether the flashing rim is shown.
struct Open(bool);

fn flash_view(state: &Open, _: &mut Cx<Open>) -> El {
    let mut root = col().w_full().h_full();
    if state.0 {
        root = root.child(
            el().key("rim")
                .size_px(100.0, 40.0)
                .absolute(20.0, 30.0)
                .border(Color::rgb(80, 160, 255), 2.0)
                .flash(Flash::pane_focus_rim()),
        );
    }
    root
}

fn rim(rt: &Runtime<Open>) -> (Rect, u8, f32) {
    let p = rt
        .scene()
        .rects
        .iter()
        .find(|r| r.border_width > 0.0)
        .unwrap();
    (p.rect, p.border_color.a, p.border_width)
}

#[test]
fn a_flash_plays_its_keyframes_and_stops() {
    let mut rt = Runtime::new(Open(false), flash_view, (200.0, 100.0), Env::default());
    rt.frame(0.0);
    assert!(!rt.animating());
    *rt.state_mut() = Open(true);
    rt.frame(1.0 / 60.0);
    // Started at this frame: t = 0 -> opacity 1 (255), full border.
    let (_, start_a, start_w) = rim(&rt);
    assert_eq!(start_a, 255);
    assert!(near(start_w, 2.0));
    assert!(rt.animating());
    // 24% of 1.5 s = 0.36 s: opacity 0.42.
    rt.frame(0.35);
    let (_, a, _) = rim(&rt);
    assert!(
        (i32::from(a) - (255.0 * 0.42_f32).round() as i32).abs() <= 2,
        "{a}"
    );
    // 46% = 0.69 s: faded to zero, still finished at 1.5 s.
    rt.frame(0.34);
    let (_, a, _) = rim(&rt);
    assert_eq!(a, 0);
    rt.frame(0.85);
    assert!(!rt.animating());
    let rev = rt.scene_revision();
    for _ in 0..10 {
        assert!(!rt.frame(1.0 / 60.0));
    }
    assert_eq!(rt.scene_revision(), rev);
}

// ---- collapsible height reveal ----

// ---- transform composition: shimmer and sweep inside an entering element ----

// ---- enter slide fraction and clip reveal ----
