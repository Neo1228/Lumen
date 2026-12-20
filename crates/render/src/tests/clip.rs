#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{Color, El, Rect, RoundedClip, Size, build_scene};

use crate::headless::{Snapshot, render_headless};
use crate::instances::round_clip_params;

fn render(root: &El, width: u32, height: u32) -> Option<Snapshot> {
    let scene = build_scene(root, width as f32, height as f32);
    render_headless(&scene, width, height).ok()
}

fn pixel(snap: &Snapshot, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * snap.width + x) * 4) as usize;
    [
        snap.pixels[i],
        snap.pixels[i + 1],
        snap.pixels[i + 2],
        snap.pixels[i + 3],
    ]
}

fn lit(p: [u8; 4]) -> bool {
    p[0] > 200 && p[1] > 200 && p[2] > 200
}

fn dark(p: [u8; 4]) -> bool {
    p[0] < 24 && p[1] < 24 && p[2] < 24
}

/// 100x80 box with a radius-20 outline holding a full-size white child.
fn boxed(round: bool) -> El {
    let outer = El::column()
        .size(Size::Fixed(100.0), Size::Fixed(80.0))
        .radius(20.0)
        .child(
            El::column()
                .size(Size::Grow(1.0), Size::Grow(1.0))
                .fill(Color::rgb(255, 255, 255)),
        );
    if round {
        outer.clip_rounded()
    } else {
        outer.clip()
    }
}

#[test]
fn rounded_clip_cuts_child_rect_corners() {
    let Some(snap) = render(&boxed(true), 100, 80) else {
        return; // no GPU adapter available
    };
    for (x, y) in [(0, 0), (99, 0), (0, 79), (99, 79), (3, 3), (96, 76)] {
        assert!(
            dark(pixel(&snap, x, y)),
            "({x},{y}) {:?}",
            pixel(&snap, x, y)
        );
    }
    for (x, y) in [(20, 20), (50, 40), (50, 0), (0, 40), (99, 40), (50, 79)] {
        assert!(
            lit(pixel(&snap, x, y)),
            "({x},{y}) {:?}",
            pixel(&snap, x, y)
        );
    }
    // The arc is anti-aliased: a pixel straddling it is neither fully lit nor dark.
    let partial = (0..20)
        .flat_map(|x| (0..20).map(move |y| (x, y)))
        .filter(|&(x, y)| {
            let v = pixel(&snap, x, y)[0];
            v > 24 && v < 232
        })
        .count();
    assert!(partial >= 8, "anti-aliased arc pixels: {partial}");
}

#[test]
fn round_clip_params_resolve_and_fast_path() {
    let none = ([0.0; 4], [0.0; 4]);
    assert_eq!(round_clip_params(None), none);
    let rect = Rect::new(10.0, 20.0, 100.0, 40.0);
    // Zero radii and degenerate rects take the fast path.
    assert_eq!(
        round_clip_params(Some(RoundedClip {
            rect,
            radii: [0.0; 4]
        })),
        none
    );
    assert_eq!(
        round_clip_params(Some(RoundedClip {
            rect: Rect::new(0.0, 0.0, 0.0, 10.0),
            radii: [4.0; 4]
        })),
        none
    );
    assert_eq!(
        round_clip_params(Some(RoundedClip {
            rect: Rect::new(f32::NAN, 0.0, 10.0, 10.0),
            radii: [4.0; 4]
        })),
        none
    );
    // Uniform radius clamps to half the short side (CSS), rect becomes x0y0x1y1.
    let (r, radii) = round_clip_params(Some(RoundedClip {
        rect,
        radii: [999.0; 4],
    }));
    assert_eq!(r, [10.0, 20.0, 110.0, 60.0]);
    assert_eq!(radii, [20.0; 4]);
}
