//! Text shimmer: the highlight band at the start, middle and end of the sweep.

#![allow(clippy::unwrap_used, reason = "tests unwrap")]

use crate::el::{El, col};
use crate::geometry::{Color, Rect};
use crate::runtime::{Cx, Env, Runtime, SHIMMER_PERIOD};
use crate::scene::SHIMMER_LAYERS;

const BASE: Color = Color::rgb(120, 120, 120);
const HIGH: Color = Color::rgb(250, 250, 250);

fn view(_: &(), _: &mut Cx<()>) -> El {
    col().w_full().h_full().child(
        El::text("Working through it", 14.0, BASE)
            .size_px(160.0, 20.0)
            .shimmer(HIGH),
    )
}

fn runtime() -> Runtime<()> {
    let mut rt = Runtime::new((), view, (300.0, 100.0), Env::default());
    rt.frame(0.0);
    rt
}

/// Clips of the overlays, widest band first.
fn bands(rt: &Runtime<()>) -> Vec<Rect> {
    let shimmer = rt.scene().shimmers[0];
    (0..SHIMMER_LAYERS)
        .map(|n| rt.scene().texts[shimmer.first as usize + n].clip.unwrap())
        .collect()
}

#[test]
fn the_text_is_followed_by_three_overlays_in_rising_mixes_of_the_highlight() {
    let rt = runtime();
    let texts = &rt.scene().texts;
    assert_eq!(texts.len(), 1 + SHIMMER_LAYERS);
    assert_eq!(texts[0].color, BASE);
    assert!(texts[1].color.r < texts[2].color.r && texts[2].color.r < texts[3].color.r);
    assert_eq!(texts[3].color, HIGH);
    assert!(texts.iter().all(|t| t.content == texts[0].content));
}

#[test]
fn the_band_sweeps_left_to_right_and_leaves_no_trace_at_the_ends() {
    let mut rt = runtime();
    // t = 0: the band is still left of the text.
    assert!(bands(&rt).iter().all(|b| b.w == 0.0), "{:?}", bands(&rt));
    assert!(rt.animating(), "a smooth sweep needs every frame");
    // t = 25%.
    rt.frame(SHIMMER_PERIOD * 0.25);
    let early = bands(&rt);
    assert!(early[0].w > 0.0, "{early:?}");
    // The narrow bright band sits inside the wide one.
    assert!(early[2].x >= early[0].x && early[2].x + early[2].w <= early[0].x + early[0].w + 0.01);
    // t = 50%: further right.
    rt.frame(SHIMMER_PERIOD * 0.25);
    let mid = bands(&rt);
    assert!(mid[0].x > early[0].x, "{mid:?} vs {early:?}");
    // The band never leaves the text's box.
    let area = rt.scene().shimmers[0].area;
    for band in &mid {
        assert!(band.x >= area.x - 0.01 && band.x + band.w <= area.x + area.w + 0.01);
    }
    // t = 100%: the sweep ended and restarted off the left edge.
    rt.frame(SHIMMER_PERIOD * 0.5);
    assert!(bands(&rt).iter().all(|b| b.w == 0.0), "{:?}", bands(&rt));
}

#[test]
fn reduced_motion_shows_plain_text() {
    let mut rt = Runtime::new((), view, (300.0, 100.0), Env::default());
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    for _ in 0..40 {
        assert!(!rt.frame(0.05));
        assert!(bands(&rt).iter().all(|b| b.w == 0.0));
    }
    assert!(!rt.animating());
}

#[test]
fn the_sweep_follows_the_clock_not_the_frame_rate() {
    let mut fine = runtime();
    let mut coarse = runtime();
    for _ in 0..30 {
        fine.frame(1.0 / 60.0);
    }
    coarse.frame(0.5);
    assert_eq!(bands(&fine), bands(&coarse));
}
