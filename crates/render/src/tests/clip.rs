#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use glyphon::TextBounds;
use lumen_ui::{
    Color, El, Rect, RectPrimitive, RoundedClip, Scene, Size, TextPrimitive, build_scene,
};

use crate::headless::{Snapshot, render_headless};
use crate::instances::{INSTANCE_FLOATS, push_rect, round_clip_params};
use crate::text::{CachedText, collect_text_areas, rounded_text_bands, text_key};

const WHITE_SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="0" y="0" width="24" height="24" fill="currentColor"/></svg>"#;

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
fn plain_clip_keeps_the_rect_corners() {
    let Some(snap) = render(&boxed(false), 100, 80) else {
        return;
    };
    for (x, y) in [(0, 0), (99, 0), (0, 79), (99, 79)] {
        assert!(lit(pixel(&snap, x, y)));
    }
}

#[test]
fn per_corner_rounded_clip_only_cuts_the_rounded_corners() {
    let root = El::column()
        .size(Size::Fixed(100.0), Size::Fixed(80.0))
        .radius_top(24.0)
        .clip_rounded()
        .child(
            El::column()
                .size(Size::Grow(1.0), Size::Grow(1.0))
                .fill(Color::rgb(255, 255, 255)),
        );
    let Some(snap) = render(&root, 100, 80) else {
        return;
    };
    assert!(dark(pixel(&snap, 0, 0)));
    assert!(dark(pixel(&snap, 99, 0)));
    assert!(lit(pixel(&snap, 0, 79)), "bottom-left stays square");
    assert!(lit(pixel(&snap, 99, 79)), "bottom-right stays square");
    assert!(lit(pixel(&snap, 50, 5)));
}

#[test]
fn rounded_clip_cuts_icons() {
    let icon = El::icon(WHITE_SVG, 24.0, Color::rgb(255, 255, 255));
    let root = El::column()
        .size(Size::Fixed(48.0), Size::Fixed(48.0))
        .radius(24.0)
        .clip_rounded()
        .child(icon);
    let Some(snap) = render(&root, 48, 48) else {
        return;
    };
    // Icon covers 0..24 in both axes; the circle (centre 24, 24, r 24) cuts
    // the corner at the origin but not the part near the centre.
    assert!(dark(pixel(&snap, 1, 1)), "{:?}", pixel(&snap, 1, 1));
    assert!(dark(pixel(&snap, 4, 4)), "{:?}", pixel(&snap, 4, 4));
    assert!(lit(pixel(&snap, 20, 20)), "{:?}", pixel(&snap, 20, 20));
    // Same icon under a plain clip reaches the corner.
    let plain = El::column()
        .size(Size::Fixed(48.0), Size::Fixed(48.0))
        .radius(24.0)
        .clip()
        .child(El::icon(WHITE_SVG, 24.0, Color::rgb(255, 255, 255)));
    let Some(snap) = render(&plain, 48, 48) else {
        return;
    };
    assert!(lit(pixel(&snap, 1, 1)));
}

#[test]
fn rounded_clip_cuts_text_at_the_arc() {
    let text = || El::text("WWWWWW", 24.0, Color::rgb(255, 255, 255)).width(Size::Fixed(200.0));
    let sized = |el: El| el.size(Size::Fixed(120.0), Size::Fixed(60.0)).radius(30.0);
    let rounded = sized(El::column()).clip_rounded().child(text());
    let plain = sized(El::column()).clip().child(text());
    let (Some(round_snap), Some(plain_snap)) = (render(&rounded, 120, 60), render(&plain, 120, 60))
    else {
        return;
    };
    // Region outside the top-left arc (centre 30,30 r 30), 1.5 px margin.
    let outside = |x: u32, y: u32| {
        let (dx, dy) = (x as f32 + 0.5 - 30.0, y as f32 + 0.5 - 30.0);
        x < 30 && y < 30 && (dx * dx + dy * dy).sqrt() > 31.5
    };
    let mut plain_lit = 0;
    for y in 0..30 {
        for x in 0..30 {
            if !outside(x, y) {
                continue;
            }
            assert!(
                !lit(pixel(&round_snap, x, y)),
                "text bled outside the arc at ({x},{y}): {:?}",
                pixel(&round_snap, x, y)
            );
            if pixel(&plain_snap, x, y)[0] > 64 {
                plain_lit += 1;
            }
        }
    }
    assert!(
        plain_lit > 0,
        "control: plain clip draws text in the corner zone"
    );
    // Text well inside the shape is unaffected.
    let inner_lit = (30..90)
        .flat_map(|x| (10..50).map(move |y| (x, y)))
        .filter(|&(x, y)| pixel(&round_snap, x, y)[0] > 128)
        .count();
    assert!(inner_lit > 50, "{inner_lit}");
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

#[test]
fn push_rect_appends_the_rounded_clip_after_the_radii() {
    let prim = RectPrimitive::new(Rect::new(0.0, 0.0, 50.0, 50.0), Color::rgb(1, 2, 3))
        .with_clip(Rect::new(0.0, 0.0, 50.0, 50.0))
        .with_clip_round(RoundedClip {
            rect: Rect::new(0.0, 0.0, 50.0, 50.0),
            radii: [8.0, 0.0, 0.0, 0.0],
        });
    let mut out = Vec::new();
    push_rect(&mut out, &prim, false);
    assert_eq!(out.len(), INSTANCE_FLOATS);
    assert_eq!(&out[24..28], &[0.0, 0.0, 50.0, 50.0]);
    assert_eq!(&out[28..32], &[8.0, 0.0, 0.0, 0.0]);
    let mut plain = prim.clone();
    plain.clip_round = None;
    out.clear();
    push_rect(&mut out, &plain, false);
    assert_eq!(&out[24..32], &[0.0; 8]);
}

#[test]
fn text_bands_follow_the_rounded_outline() {
    let clip = RoundedClip {
        rect: Rect::new(0.0, 0.0, 100.0, 60.0),
        radii: [20.0, 20.0, 0.0, 0.0],
    };
    let full = TextBounds {
        left: 0,
        top: 0,
        right: 100,
        bottom: 60,
    };
    let bands = rounded_text_bands(full, &clip);
    assert!(bands.len() > 5, "staircase along the arc: {}", bands.len());
    // First row is inset on both sides; the first band is the narrowest.
    let first = bands[0];
    assert!(first.left >= 8 && first.right <= 92, "{first:?}");
    // Insets shrink monotonically toward the middle, then one wide band.
    for pair in bands.windows(2) {
        assert!(pair[1].left <= pair[0].left && pair[1].right >= pair[0].right);
        assert!(pair[1].top >= pair[0].bottom);
    }
    let last = bands[bands.len() - 1];
    assert_eq!((last.left, last.right, last.bottom), (0, 100, 60));
    // Every band pixel row sits inside the outline.
    for band in &bands {
        let (l, r) = clip.row_extent(band.top as f32 + 0.5).unwrap();
        assert!(band.left as f32 >= l - 1e-3 && band.right as f32 <= r + 1e-3);
    }
    // Bounds narrower than the shape stay narrow; rows outside are dropped.
    let narrow = TextBounds {
        left: 40,
        top: 55,
        right: 60,
        bottom: 80,
    };
    let bands = rounded_text_bands(narrow, &clip);
    assert_eq!(bands.len(), 1);
    assert_eq!((bands[0].left, bands[0].right), (40, 60));
    assert_eq!((bands[0].top, bands[0].bottom), (55, 60));
    // Fully outside: nothing.
    let away = TextBounds {
        left: 200,
        top: 0,
        right: 220,
        bottom: 20,
    };
    assert!(rounded_text_bands(away, &clip).is_empty());
}

#[test]
fn collect_text_areas_reuses_its_buffer_and_matches_rounded_bands() {
    use crate::fonts::font_system;
    use glyphon::{Buffer, Metrics};
    use std::collections::HashMap;

    let clip = RoundedClip {
        rect: Rect::new(0.0, 0.0, 100.0, 60.0),
        radii: [20.0, 20.0, 0.0, 0.0],
    };
    let white = Color::rgb(255, 255, 255);
    let mut scene = Scene::default();
    let mut clipped = TextPrimitive::new(Rect::new(10.0, 10.0, 100.0, 60.0), "hello", 14.0, white);
    clipped.clip = Some(Rect::new(0.0, 0.0, 100.0, 60.0));
    clipped.clip_round = Some(clip);
    scene.texts.push(clipped);
    scene.texts.push(
        TextPrimitive::new(Rect::new(0.0, 0.0, 50.0, 20.0), "overlay", 14.0, white).with_layer(1),
    );
    let keys: Vec<_> = scene.texts.iter().map(text_key).collect();
    let mut cache = HashMap::new();
    let mut fonts = font_system();
    for key in &keys {
        let buffer = Buffer::new(&mut fonts, Metrics::new(14.0, 19.0));
        cache.insert(
            *key,
            CachedText {
                buffer,
                generation: 1,
            },
        );
    }
    // The clipped text: rect expanded by 2 px and +24/+6, intersected with the clip.
    let bounds = TextBounds {
        left: 8,
        top: 8,
        right: 100,
        bottom: 60,
    };
    let bands = rounded_text_bands(bounds, &clip);
    assert!(!bands.is_empty());
    let mut areas = Vec::new();
    collect_text_areas(&scene, &keys, &cache, 0, &mut areas);
    assert_eq!(areas.len(), bands.len());
    for (spec, band) in areas.iter().zip(&bands) {
        assert_eq!(spec.text, 0);
        assert_eq!((spec.bounds.left, spec.bounds.top), (band.left, band.top));
        assert_eq!(
            (spec.bounds.right, spec.bounds.bottom),
            (band.right, band.bottom)
        );
    }
    collect_text_areas(&scene, &keys, &cache, 1, &mut areas);
    assert_eq!(areas.len(), 1);
    assert_eq!(areas[0].text, 1);
    // The same Vec is filled again without reallocating.
    let capacity = areas.capacity();
    collect_text_areas(&scene, &keys, &cache, 0, &mut areas);
    assert_eq!(areas.capacity(), capacity);
}
