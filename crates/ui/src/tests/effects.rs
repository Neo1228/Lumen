//! Motion effects: skeleton sweep, Tailwind pulse curve, keyframed flashes, collapsible height
//! reveal, and transforms composed with enter motion (shimmer band inside an entering element).

#![allow(clippy::unwrap_used, reason = "tests unwrap")]

use crate::el::{El, col, el, row};
use crate::geometry::{Color, Rect};
use crate::runtime::{
    Cx, Easing, Enter, Env, Flash, Runtime, SKELETON_PERIOD, Transition, transitions,
};
use crate::scene::TextPrimitive;

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.05
}

// ---- skeleton shimmer sweep ----

const BAR_FILL: Color = Color::rgba(255, 255, 255, 18);
const HIGHLIGHT: Color = Color::rgba(255, 255, 255, 18);

fn sweep_view(_: &(), _: &mut Cx<()>) -> El {
    col().w_full().h_full().child(
        el().key("bar")
            .size_px(100.0, 12.0)
            .fill(BAR_FILL)
            .radius(3.0)
            .sweep(HIGHLIGHT),
    )
}

#[test]
fn the_skeleton_band_sweeps_ease_in_out_once_per_period() {
    let mut rt = Runtime::new((), sweep_view, (200.0, 50.0), Env::default());
    rt.frame(0.0);
    assert!(rt.animating(), "a smooth sweep needs every frame");
    let strips = |rt: &Runtime<()>| -> Vec<(Rect, Color)> {
        let sweep = rt.scene().sweeps[0];
        (0..crate::SWEEP_LAYERS as u32)
            .map(|n| {
                let p = &rt.scene().rects[(sweep.first + n) as usize];
                (p.rect, p.fill)
            })
            .collect()
    };
    // t = 0: the band is still a full bar width left of the box.
    let start = strips(&rt);
    assert!(start.iter().all(|(r, _)| r.x + r.w <= 0.001), "{start:?}");
    // t = 25%: eased position matches CSS ease-in-out (not linear).
    rt.frame(SKELETON_PERIOD * 0.25);
    let quarter = strips(&rt);
    let eased = Easing::CssEaseInOut.apply(0.25);
    assert!(eased < 0.25, "ease-in-out starts slow: {eased}");
    let expected_left = -100.0 + eased * 200.0;
    assert!(near(quarter[0].0.x, expected_left), "{:?}", quarter[0].0);
    // t = 50%: the band covers the bar; the middle strip carries the full highlight.
    let mut rt2 = Runtime::new((), sweep_view, (200.0, 50.0), Env::default());
    rt2.frame(0.0);
    rt2.frame(SKELETON_PERIOD * 0.5);
    let mid = strips(&rt2);
    assert!(near(mid[0].0.x, 0.0), "{:?}", mid[0].0);
    let peak = mid.iter().map(|(_, c)| c.a).max().unwrap();
    assert_eq!(peak, 18, "highlight alpha at the band centre");
    // Strips are clipped to the bar's rounded box.
    let sweep = rt2.scene().sweeps[0];
    for n in 0..crate::SWEEP_LAYERS as u32 {
        let p = &rt2.scene().rects[(sweep.first + n) as usize];
        assert_eq!(p.clip, Some(Rect::new(0.0, 0.0, 100.0, 12.0)));
        assert_eq!(p.clip_round.unwrap().radii, [3.0; 4]);
    }
    // t = 100%: restarts at the left edge.
    rt2.frame(SKELETON_PERIOD * 0.5);
    assert!(strips(&rt2).iter().all(|(r, _)| r.x + r.w <= 0.001));
}

#[test]
fn reduced_motion_paints_the_plain_skeleton_fill() {
    let mut rt = Runtime::new((), sweep_view, (200.0, 50.0), Env::default());
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    for _ in 0..20 {
        assert!(!rt.frame(0.05));
        let sweep = rt.scene().sweeps[0];
        for n in 0..crate::SWEEP_LAYERS as u32 {
            assert_eq!(rt.scene().rects[(sweep.first + n) as usize].fill.a, 0);
        }
    }
    assert!(!rt.animating());
}

// ---- Tailwind animate-pulse ----

fn pulse_view(_: &(), _: &mut Cx<()>) -> El {
    col().w_full().h_full().child(
        el().key("p")
            .size_px(40.0, 8.0)
            .fill(Color::rgba(200, 200, 200, 200))
            .pulse(0.0),
    )
}

fn pulse_alpha(rt: &Runtime<()>) -> u8 {
    rt.scene().rects[0].fill.a
}

#[test]
fn the_pulse_follows_the_tailwind_curve_not_a_cosine() {
    let mut rt = Runtime::new((), pulse_view, (100.0, 40.0), Env::default());
    rt.frame(0.0);
    assert_eq!(pulse_alpha(&rt), 200, "0%: full");
    // 2 s period. At 1/4 of the period (leg 0.5) the curve is at 0.5 -> 0.75 * 200 = 150.
    rt.frame(0.5);
    assert_eq!(pulse_alpha(&rt), 150);
    // At 1/16 of the period the CSS curve differs from the old cosine.
    let mut rt2 = Runtime::new((), pulse_view, (100.0, 40.0), Env::default());
    rt2.frame(0.0);
    rt2.frame(0.125);
    let tailwind = 200.0 * (1.0 - 0.5 * Easing::Pulse.apply(0.125));
    let cosine = 200.0 * (0.5 + 0.5 * (std::f32::consts::FRAC_PI_8).cos());
    assert!((f32::from(pulse_alpha(&rt2)) - tailwind).abs() <= 1.5);
    assert!((f32::from(pulse_alpha(&rt2)) - cosine).abs() > 0.5);
    // 50%: the floor (0.5 * 200 = 100); 100%: full again.
    rt.frame(0.5);
    assert_eq!(pulse_alpha(&rt), 100);
    rt.frame(0.5);
    rt.frame(0.5);
    assert_eq!(pulse_alpha(&rt), 200);
}

// ---- worker dock dot wave ----

fn wave_view(_: &(), _: &mut Cx<()>) -> El {
    col().w_full().h_full().child(
        el().key("dot")
            .size_px(2.0, 2.0)
            .fill(Color::rgba(240, 177, 0, 255))
            .pulse_wave(0.0),
    )
}

#[test]
fn the_worker_dock_dot_wave_steps_six_times_per_half_second() {
    let mut rt = Runtime::new((), wave_view, (40.0, 40.0), Env::default());
    rt.frame(0.0);
    assert_eq!(rt.scene().rects[0].fill.a, 77, "0%: 0.3 * 255");
    assert!(!rt.animating(), "stepped: the host wakes per step");
    let wait = rt.next_step_in().unwrap();
    assert!((wait - 1.0 / 12.0).abs() < 1e-6, "{wait}");
    // 100 ms into the first 500 ms segment: step 1 of 6 -> 0.4 opacity (102).
    rt.frame(0.10);
    assert_eq!(rt.scene().rects[0].fill.a, 102);
    // 300 ms -> step 3 of 6 -> 0.6 opacity (153).
    rt.frame(0.20);
    assert_eq!(rt.scene().rects[0].fill.a, 153);
    // 500 ms: peak 0.9 (230).
    rt.frame(0.20);
    assert_eq!(rt.scene().rects[0].fill.a, 230);
    // 1 s: back at the floor (77); the half-second hold keeps it there at 1.5 s.
    rt.frame(0.50);
    assert_eq!(rt.scene().rects[0].fill.a, 77);
    rt.frame(0.50);
    assert_eq!(rt.scene().rects[0].fill.a, 77);
    // A 250 ms phase delay starts later: at t = 0 it rests at 0.3.
    fn delayed(_: &(), _: &mut Cx<()>) -> El {
        col().w_full().h_full().child(
            el().key("dot")
                .size_px(2.0, 2.0)
                .fill(Color::rgba(240, 177, 0, 255))
                .pulse_wave(0.125),
        )
    }
    let mut d = Runtime::new((), delayed, (40.0, 40.0), Env::default());
    d.frame(0.0);
    assert_eq!(d.scene().rects[0].fill.a, 77);
    let mut still = Runtime::new((), wave_view, (40.0, 40.0), Env::default());
    still.set_reduce_motion(true);
    still.frame(0.0);
    assert_eq!(still.scene().rects[0].fill.a, 230, "holds 0.9");
    assert!(still.next_step_in().is_none());
}

// ---- keyframed flashes ----

fn flash_view(state: &bool, _: &mut Cx<bool>) -> El {
    let mut root = col().w_full().h_full();
    if *state {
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

fn rim(rt: &Runtime<bool>) -> (Rect, u8, f32) {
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
    let mut rt = Runtime::new(false, flash_view, (200.0, 100.0), Env::default());
    rt.frame(0.0);
    assert!(!rt.animating());
    *rt.state_mut() = true;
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
        (a as i32 - (255.0 * 0.42_f32).round() as i32).abs() <= 2,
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

#[test]
fn the_workspace_reveal_scales_and_holds_first_stop_under_reduced_motion() {
    fn view(state: &bool, _: &mut Cx<bool>) -> El {
        let mut root = col().w_full().h_full();
        if *state {
            root = root.child(
                el().key("glow")
                    .size_px(100.0, 40.0)
                    .border(Color::rgb(80, 160, 255), 1.5)
                    .flash(Flash::workspace_reveal()),
            );
        }
        root
    }
    let mut rt = Runtime::new(false, view, (200.0, 100.0), Env::default());
    rt.frame(0.0);
    *rt.state_mut() = true;
    rt.frame(0.05);
    let rect0 = rt.scene().rects[0].rect;
    assert!(near(rect0.w, 100.0 * 0.992), "{rect0:?}");
    rt.frame(0.31); // 24% of 1.5 s
    let rect = rt.scene().rects[0].rect;
    assert!(near(rect.w, 100.0), "{rect:?}");
    assert!(near(rect.x, 0.0), "{rect:?}");
    rt.frame(0.54); // 60%
    let rect = rt.scene().rects[0].rect;
    assert!(near(rect.w, 100.0 * 1.006), "{rect:?}");
    assert!(near(rect.x, -0.3), "{rect:?}");
    // Reduced motion holds the first stop and does not animate.
    let mut still = Runtime::new(false, view, (200.0, 100.0), Env::default());
    still.set_reduce_motion(true);
    still.frame(0.0);
    *still.state_mut() = true;
    still.frame(0.016);
    assert!(!still.animating());
    assert_eq!(still.scene().rects[0].border_color.a, 255);
}

#[test]
fn the_settings_target_holds_sixty_percent_then_fades_and_editor_flash_stays_under_reduced() {
    fn view(state: &bool, _: &mut Cx<bool>) -> El {
        let mut root = col().w_full().h_full();
        if *state {
            root = root.child(
                el().key("tint")
                    .size_px(100.0, 40.0)
                    .fill(Color::rgba(255, 255, 255, 200))
                    .flash(Flash::settings_target()),
            );
        }
        root
    }
    let mut rt = Runtime::new(false, view, (200.0, 100.0), Env::default());
    rt.frame(0.0);
    *rt.state_mut() = true;
    rt.frame(0.05);
    rt.frame(1.9); // 1.95 s of 3 s (65%)
    assert!(rt.scene().rects[0].fill.a < 200 && rt.scene().rects[0].fill.a > 0);
    rt.frame(1.1); // 3.05 s
    assert_eq!(rt.scene().rects[0].fill.a, 0);
    assert!(!rt.animating());
    // Editor reveal flash animates under reduced motion (fade only in the reference).
    fn editor(state: &bool, _: &mut Cx<bool>) -> El {
        let mut root = col().w_full().h_full();
        if *state {
            root = root.child(
                el().key("reveal")
                    .size_px(100.0, 40.0)
                    .fill(Color::rgba(80, 160, 255, 100))
                    .flash(Flash::editor_reveal()),
            );
        }
        root
    }
    let mut still = Runtime::new(false, editor, (200.0, 100.0), Env::default());
    still.set_reduce_motion(true);
    still.frame(0.0);
    *still.state_mut() = true;
    still.frame(0.016);
    still.frame(0.18); // 15% -> full
    assert!(still.scene().rects[0].fill.a >= 99);
    still.frame(0.5);
    let mid = still.scene().rects[0].fill.a;
    assert!(mid < 99 && mid > 0, "{mid}");
    still.frame(0.6);
    assert_eq!(still.scene().rects[0].fill.a, 0);
}

// ---- collapsible height reveal ----

fn collapse_view(state: &bool, _: &mut Cx<bool>) -> El {
    let open = *state;
    col()
        .w_full()
        .h_full()
        .child(
            el().key("head")
                .size_px(200.0, 20.0)
                .fill(Color::rgb(50, 50, 50)),
        )
        .child(
            col()
                .key("body")
                .size(Size::Fixed(200.0), Size::Fixed(100.0))
                .fill(Color::rgba(10, 20, 30, 200))
                .collapse(open)
                .clip()
                .child(
                    row()
                        .size_px(200.0, 100.0)
                        .fill(Color::rgba(90, 80, 70, 255)),
                ),
        )
        .child(
            el().key("foot")
                .size_px(200.0, 20.0)
                .fill(Color::rgb(70, 70, 70)),
        )
}

use crate::geometry::Size;

fn body_rect(rt: &Runtime<bool>) -> Rect {
    rt.scene()
        .rects
        .iter()
        .find(|r| r.fill.r == 10 && r.fill.g == 20)
        .map(|r| r.rect)
        .expect("body paint")
}

fn foot_y(rt: &Runtime<bool>) -> f32 {
    rt.presented("foot").unwrap().y
}

#[test]
fn a_collapsible_opens_over_200ms_and_closes_over_180ms_ease_out() {
    let mut rt = Runtime::new(false, collapse_view, (300.0, 300.0), Env::default());
    rt.frame(0.0);
    assert_eq!(body_rect(&rt).h, 0.0);
    assert_eq!(foot_y(&rt), 20.0);
    assert!(!rt.animating());
    // Open.
    *rt.state_mut() = true;
    rt.frame(1.0 / 60.0);
    let start_h = body_rect(&rt).h;
    assert!(start_h < 1.0, "{start_h}");
    assert!(rt.animating());
    rt.frame(0.10); // half of 200 ms ease-out
    let expected = 100.0 * Easing::EaseOut.apply(0.5);
    let h = body_rect(&rt).h;
    assert!(near(h, expected), "{h} vs {expected}");
    assert!(near(foot_y(&rt), 20.0 + h));
    // Opacity follows the same fraction.
    let child = rt.scene().rects.iter().find(|r| r.fill.r == 90).unwrap();
    assert!(
        near(child.fill.a as f32, 255.0 * (h / 100.0)),
        "{}",
        child.fill.a
    );
    rt.frame(0.11);
    assert_eq!(body_rect(&rt).h, 100.0);
    assert_eq!(foot_y(&rt), 120.0);
    assert!(!rt.animating());
    // Close over 180 ms.
    *rt.state_mut() = false;
    rt.frame(1.0 / 60.0);
    assert!(body_rect(&rt).h > 90.0);
    rt.frame(0.09); // half of 180 ms ease-out
    let expected = 100.0 * (1.0 - Easing::EaseOut.apply(0.5));
    let h = body_rect(&rt).h;
    assert!(near(h, expected), "{h} vs {expected}");
    rt.frame(0.10);
    assert_eq!(body_rect(&rt).h, 0.0);
    assert_eq!(foot_y(&rt), 20.0);
    assert!(!rt.animating());
}

#[test]
fn a_collapsible_snaps_under_reduced_motion() {
    let mut rt = Runtime::new(false, collapse_view, (300.0, 300.0), Env::default());
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    *rt.state_mut() = true;
    rt.frame(0.016);
    rt.frame(0.016);
    assert_eq!(body_rect(&rt).h, 100.0);
    assert!(!rt.animating());
}

// ---- transform composition: shimmer and sweep inside an entering element ----

fn shimmer_enter_view(state: &bool, _: &mut Cx<bool>) -> El {
    let mut root = col().w_full().h_full();
    if *state {
        let enter = Enter::fade(Enter::id_of("panel"), Transition::new(0.2, Easing::Linear))
            .with_alpha(0.0)
            .with_scale(0.5, (0.0, 0.0));
        root = root.child(
            col()
                .key("panel")
                .size_px(200.0, 20.0)
                .absolute(50.0, 50.0)
                .enter(enter)
                .child(
                    El::text("Working", 14.0, Color::rgb(120, 120, 120))
                        .size_px(200.0, 20.0)
                        .shimmer(Color::rgb(250, 250, 250)),
                ),
        );
    }
    root
}

#[test]
fn a_shimmer_inside_an_entering_element_sweeps_in_the_transformed_box() {
    // Enter starts at the dirty frame (t = 0.05 s), linear over 200 ms; 50 ms later it is at 25%:
    // scale = 0.5 + 0.5 * 0.25 = 0.625 about (50, 50), so the 200 px text box is 125 px wide.
    let mut rt = Runtime::new(false, shimmer_enter_view, (400.0, 200.0), Env::default());
    rt.frame(0.0);
    rt.frame(0.9);
    *rt.state_mut() = true;
    rt.frame(1.0 / 60.0);
    rt.frame(0.08);
    let shimmer = rt.scene().shimmers[0];
    // scale = 0.5 + 0.5 * (0.08 / 0.2) = 0.7.
    let area = Rect::new(50.0, 50.0, 140.0, 14.0);
    let mut any = false;
    for n in 0..crate::SHIMMER_LAYERS as u32 {
        let p: &TextPrimitive = &rt.scene().texts[(shimmer.first + n) as usize];
        let clip = p.clip.unwrap();
        assert!(
            clip.x >= area.x - 0.01 && clip.x + clip.w <= area.x + area.w + 0.01,
            "clip {clip:?} escapes scaled area {area:?}"
        );
        any |= clip.w > 0.0;
    }
    assert!(any, "band visible during enter");
}

#[test]
fn a_shimmer_band_during_the_enter_is_scaled_with_the_box() {
    // The enter starts on a dirty frame with dt > 0; time it so the sweep is mid band while the
    // enter is half way.
    let mut rt = Runtime::new(false, shimmer_enter_view, (400.0, 200.0), Env::default());
    rt.frame(0.0);
    // Start at t = 0.5 s so the shimmer period (2 s) has a band over the text at 25%.
    rt.frame(0.5);
    *rt.state_mut() = true;
    rt.frame(1.0 / 60.0); // enter starts at t ~0.5167 s, t=0 of enter
    rt.frame(0.0833); // t ~0.6 s: sweep at phase 0.3, enter at ~0.083 s of 0.2
    let shimmer = rt.scene().shimmers[0];
    // Enter started at t = 0.5167 s; at t = 0.6 s elapsed is 83.3 ms of 200 ms (linear, 41.7%):
    // scale = 0.5 + 0.5 * 0.4167 = 0.7083.
    let area = Rect::new(50.0, 50.0, 200.0 * 0.708_33, 20.0 * 0.708_33);
    assert!(area.w < 200.0, "box scaled: {area:?}");
    let mut any = false;
    for n in 0..crate::SHIMMER_LAYERS as u32 {
        let p = &rt.scene().texts[(shimmer.first + n) as usize];
        let clip = p.clip.unwrap();
        assert!(
            clip.x >= area.x - 0.01 && clip.x + clip.w <= area.x + area.w + 0.01,
            "clip {clip:?} escapes transformed area {area:?}"
        );
        any |= clip.w > 0.0;
    }
    assert!(any, "band visible during enter");
}

// ---- enter slide fraction and clip reveal ----

fn slide_view(state: &bool, _: &mut Cx<bool>) -> El {
    let mut root = col().w_full().h_full();
    if *state {
        let enter = Enter::fade(Enter::id_of("card"), transitions::UPDATE_CARD_IN)
            .with_exit(transitions::UPDATE_CARD_OUT)
            .with_slide_fraction(1.0, 0.0);
        root = root.child(
            el().key("card")
                .size_px(120.0, 40.0)
                .absolute(100.0, 20.0)
                .fill(Color::rgba(255, 255, 255, 200))
                .enter(enter),
        );
    }
    root
}

#[test]
fn a_fractional_slide_moves_the_card_by_its_own_width() {
    let mut rt = Runtime::new(false, slide_view, (400.0, 200.0), Env::default());
    rt.frame(0.0);
    *rt.state_mut() = true;
    rt.frame(1.0 / 60.0);
    let x0 = rt.scene().rects[0].rect.x;
    assert!(near(x0, 100.0 + 120.0), "starts one card width right: {x0}");
    rt.frame(0.1); // 200 ms ease-out, half way
    let x = rt.scene().rects[0].rect.x;
    assert!(x > 100.0 && x < 220.0, "{x}");
    rt.frame(0.2);
    assert!(near(rt.scene().rects[0].rect.x, 100.0));
}

fn clip_view(state: &bool, _: &mut Cx<bool>) -> El {
    let mut root = col().w_full().h_full();
    if *state {
        let enter = Enter::fade(Enter::id_of("sheet"), transitions::KANBAN_IN)
            .with_alpha(1.0)
            .with_clip_x();
        root = root.child(
            col()
                .key("sheet")
                .size_px(200.0, 100.0)
                .absolute(50.0, 20.0)
                .enter(enter)
                .child(row().size_px(200.0, 100.0).fill(Color::rgb(30, 30, 30))),
        );
    }
    root
}

#[test]
fn the_kanban_sheet_enter_reveals_from_the_left_edge() {
    let mut rt = Runtime::new(false, clip_view, (400.0, 200.0), Env::default());
    rt.frame(0.0);
    *rt.state_mut() = true;
    rt.frame(1.0 / 60.0);
    let p = &rt.scene().rects[0];
    assert_eq!(p.rect, Rect::new(50.0, 20.0, 200.0, 100.0));
    assert!(near(p.clip.unwrap().w, 0.0), "{:?}", p.clip);
    rt.frame(0.15);
    let w = rt.scene().rects[0].clip.unwrap().w;
    assert!(w > 0.0 && w < 200.0, "{w}");
    rt.frame(0.2);
    let w = rt.scene().rects[0].clip.map_or(200.0, |c| c.w);
    assert!(near(w, 200.0), "{w}");
}
