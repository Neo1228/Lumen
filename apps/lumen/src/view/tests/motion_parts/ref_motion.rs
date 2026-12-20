//! Time-stepped checks of the reference motion helpers: every enter, exit and keyframed flash
//! is stepped on the runtime clock, and every scene returns to idle after its animation.

use crate::view::prelude::*;
use crate::view::widgets::enter::{
    Side, board_card, browser_agent_glow, compact_expansion_content, context_menu,
    feature_child_card, feature_click_ring, feature_marquee, feature_meta_pulse, feature_msg_pop,
    media_stage, onboarding_demo_alt, onboarding_demo_cursor, onboarding_demo_menu,
    onboarding_demo_messages, onboarding_demo_new_tab, onboarding_demo_picked_row,
    onboarding_demo_plus, onboarding_demo_plus_slide, onboarding_demo_terminal, quiet_turn_leave,
    settings_shell, sidebar_fold, tab_entry_caret, tour_target_ring,
};
use lumen_framework::{Cx, Enter, Env, Flash, RectPrimitive, Runtime};

const BASE: (f32, f32) = (20.0, 30.0);
const SIZE: (f32, f32) = (100.0, 40.0);

struct EnterCase {
    on: bool,
    enter: Enter,
}

fn enter_view(state: &EnterCase, _: &mut Cx<EnterCase>) -> El {
    let mut root = col().size(Size::Fixed(300.0), Size::Fixed(200.0));
    if state.on {
        root = root.child(
            row()
                .key("subject")
                .size(Size::Fixed(SIZE.0), Size::Fixed(SIZE.1))
                .absolute(BASE.0, BASE.1)
                .fill(Color::rgb(255, 255, 255))
                .enter(state.enter),
        );
    }
    root
}

fn mounted(enter: Enter) -> Runtime<EnterCase> {
    let mut rt = Runtime::new(
        EnterCase { on: false, enter },
        enter_view,
        (300.0, 200.0),
        Env::default(),
    );
    rt.frame(0.0);
    rt.state_mut().on = true;
    rt.frame(1.0 / 60.0);
    rt
}

fn subject(rt: &Runtime<EnterCase>) -> Option<RectPrimitive> {
    rt.scene()
        .rects
        .iter()
        .find(|r| r.fill.r == 255 && r.fill.g == 255 && r.fill.b == 255)
        .cloned()
}

fn near(value: f32, expected: f32) -> bool {
    (value - expected).abs() <= 0.6
}

struct FlashCase {
    on: bool,
    flash: Flash,
}

fn flash_view(state: &FlashCase, _: &mut Cx<FlashCase>) -> El {
    let mut root = col().size(Size::Fixed(300.0), Size::Fixed(200.0));
    if state.on {
        root = root.child(
            row()
                .key("subject")
                .size(Size::Fixed(SIZE.0), Size::Fixed(SIZE.1))
                .absolute(BASE.0, BASE.1)
                .border(Color::rgb(200, 150, 100), 2.0)
                .flash(state.flash),
        );
    }
    root
}

fn flash_subject(rt: &Runtime<FlashCase>) -> RectPrimitive {
    rt.scene()
        .rects
        .iter()
        .find(|r| r.border_width > 0.0)
        .cloned()
        .expect("flashed subject")
}

fn flash_rt(flash: Flash) -> Runtime<FlashCase> {
    let mut rt = Runtime::new(
        FlashCase { on: true, flash },
        flash_view,
        (300.0, 200.0),
        Env::default(),
    );
    rt.frame(0.0);
    rt
}

type Check = Box<dyn Fn(&RectPrimitive) -> bool>;

fn assert_flash_steps(name: &str, flash: Flash, checks: Vec<(f32, Check)>) {
    let mut rt = flash_rt(flash);
    let mut elapsed = 0.0_f32;
    for (at, check) in checks {
        if at > elapsed {
            rt.frame(at - elapsed);
            elapsed = at;
        }
        let p = flash_subject(&rt);
        assert!(check(&p), "{name} at {at} s: {p:?}");
    }
    // Removing the animated element must stop all motion and repaints.
    rt.state_mut().on = false;
    rt.frame(1.0 / 60.0);
    assert!(!rt.animating(), "{name} still animating after removal");
    let rev = rt.scene_revision();
    for _ in 0..10 {
        assert!(!rt.frame(1.0 / 60.0), "{name} idle repaint");
    }
    assert_eq!(rt.scene_revision(), rev, "{name} idle revision");
    assert!(rt.next_step_in().is_none(), "{name} stepped loop");
}

fn border_alpha_is(expected: u8) -> Check {
    Box::new(move |p| {
        let got = p.border_color.a;
        (i32::from(got) - i32::from(expected)).abs() <= 2
    })
}

fn width_is(expected: f32) -> Check {
    Box::new(move |p| near(p.rect.w, expected))
}

fn on_border(check: impl Fn(&RectPrimitive) -> bool + 'static) -> Check {
    Box::new(check)
}

#[test]
fn settings_shell_and_media_stage_enters_step_to_settled() {
    // settings-shell-enter: 180 ms ease-out, opacity 0 and translateY(8px) to settled.
    let mut rt = mounted(settings_shell("settings.shell"));
    let p = subject(&rt).expect("settings shell");
    assert!(near(p.rect.y, BASE.1 + 8.0), "{}", p.rect.y);
    assert_eq!(p.fill.a, 0);
    assert!(rt.animating());
    rt.frame(0.09);
    let mid = subject(&rt).expect("settings shell mid");
    assert!(
        mid.rect.y > BASE.1 && mid.rect.y < BASE.1 + 8.0,
        "{}",
        mid.rect.y
    );
    assert!(mid.fill.a > 0 && mid.fill.a < 255, "{}", mid.fill.a);
    rt.frame(0.09);
    let done = subject(&rt).expect("settings shell done");
    assert!(near(done.rect.y, BASE.1), "{}", done.rect.y);
    assert_eq!(done.fill.a, 255);
    assert!(!rt.animating());

    // media-stage-crossfade: 120 ms ease-out from opacity 0.28.
    let mut rt = mounted(media_stage("media.1"));
    let p = subject(&rt).expect("media stage");
    assert!((i32::from(p.fill.a) - 71).abs() <= 2, "{}", p.fill.a);
    assert!(near(p.rect.y, BASE.1), "no slide");
    rt.frame(0.06);
    let mid = subject(&rt).expect("media stage mid");
    assert!(mid.fill.a > 71 && mid.fill.a < 255, "{}", mid.fill.a);
    rt.frame(0.06);
    assert_eq!(subject(&rt).expect("media stage done").fill.a, 255);
    assert!(!rt.animating());
}

#[test]
fn compact_and_child_card_content_reveals_step_to_settled() {
    let mut rt = mounted(compact_expansion_content("compact.content"));
    let p = subject(&rt).expect("compact content");
    assert!(near(p.rect.y, BASE.1 - 2.0), "{}", p.rect.y);
    assert_eq!(p.fill.a, 0);
    rt.frame(0.18);
    let done = subject(&rt).expect("compact content done");
    assert!(near(done.rect.y, BASE.1), "{}", done.rect.y);
    assert_eq!(done.fill.a, 255);
    assert!(!rt.animating());

    let mut rt = mounted(feature_child_card("feature.child"));
    let p = subject(&rt).expect("child card");
    assert!(near(p.rect.y, BASE.1 + 4.0), "{}", p.rect.y);
    assert_eq!(p.fill.a, 0);
    rt.frame(0.13);
    let mid = subject(&rt).expect("child card mid");
    assert!(
        mid.rect.y > BASE.1 && mid.rect.y < BASE.1 + 4.0,
        "{}",
        mid.rect.y
    );
    rt.frame(0.13);
    let done = subject(&rt).expect("child card done");
    assert!(near(done.rect.y, BASE.1), "{}", done.rect.y);
    assert_eq!(done.fill.a, 255);
    assert!(!rt.animating());
}

#[test]
fn board_cards_enter_240ms_and_exit_180ms_with_scale_096() {
    let mut rt = mounted(board_card("dashboard.card.0"));
    let p = subject(&rt).expect("board card");
    assert!(near(p.rect.w, SIZE.0 * 0.96), "{}", p.rect.w);
    assert!(near(p.rect.h, SIZE.1 * 0.96), "{}", p.rect.h);
    assert_eq!(p.fill.a, 0);
    rt.frame(0.12);
    let mid = subject(&rt).expect("board card mid");
    assert!(
        mid.rect.w > SIZE.0 * 0.96 && mid.rect.w < SIZE.0,
        "{}",
        mid.rect.w
    );
    rt.frame(0.12);
    let done = subject(&rt).expect("board card done");
    assert!(near(done.rect.w, SIZE.0), "{}", done.rect.w);
    assert_eq!(done.fill.a, 255);
    assert!(!rt.animating());

    // Exit: 180 ms cubic-bezier(0.4, 0, 1, 1) back to scale 0.96 and opacity 0.
    rt.state_mut().on = false;
    rt.frame(1.0 / 60.0);
    let ghost = subject(&rt).expect("board ghost");
    assert!(near(ghost.rect.w, SIZE.0), "{}", ghost.rect.w);
    rt.frame(0.09);
    let mid = subject(&rt).expect("board ghost mid");
    assert!(
        mid.rect.w < SIZE.0 && mid.rect.w > SIZE.0 * 0.96,
        "{}",
        mid.rect.w
    );
    assert!(mid.fill.a < 255, "{}", mid.fill.a);
    rt.frame(0.10);
    assert!(subject(&rt).is_none());
    assert!(!rt.animating());
}

#[test]
fn context_menus_zoom_from_098_and_close_at_095() {
    let enter = context_menu("context.menu.0", Side::Bottom);
    assert_eq!(enter.scale, 0.98);
    assert_eq!(enter.exit_scale, Some(0.95));
    assert_eq!(enter.slide, (0.0, -8.0));
    assert_eq!(enter.origin, (0.5, 0.0));
    assert_eq!(enter.enter, lumen_framework::transitions::POPOVER_IN);
    let right = context_menu("context.menu.1", Side::Right);
    assert_eq!(right.slide, (-8.0, 0.0));
    assert_eq!(right.origin, (0.0, 0.5));

    let mut rt = mounted(enter);
    let p = subject(&rt).expect("context menu");
    assert!(near(p.rect.w, SIZE.0 * 0.98), "{}", p.rect.w);
    assert!(near(p.rect.y, BASE.1 - 8.0), "{}", p.rect.y);
    assert_eq!(p.fill.a, 0);
    rt.frame(0.15);
    let done = subject(&rt).expect("context menu settled");
    assert!(near(done.rect.w, SIZE.0), "{}", done.rect.w);
    assert_eq!(done.fill.a, 255);
    assert!(!rt.animating());

    rt.state_mut().on = false;
    rt.frame(1.0 / 60.0);
    rt.frame(0.149);
    let ghost = subject(&rt).expect("context menu ghost");
    assert!(near(ghost.rect.w, SIZE.0 * 0.95), "{}", ghost.rect.w);
    assert_eq!(ghost.fill.a, 0);
    rt.frame(0.01);
    assert!(subject(&rt).is_none());
    assert!(!rt.animating());
}

#[test]
fn sidebar_fold_clips_vertically_and_moves_the_opposite_way_on_exit() {
    let mut rt = mounted(sidebar_fold("sidebar.workspaces", 12.0));
    let p = subject(&rt).expect("sidebar list");
    assert!(near(p.rect.y, BASE.1 - 12.0), "{}", p.rect.y);
    let clip = p.clip.expect("vertical reveal clip");
    assert!(clip.h < 1.0, "{clip:?}");
    assert_eq!(p.fill.a, 255, "clip only, no fade");
    rt.frame(0.09);
    let mid = subject(&rt).expect("sidebar list mid");
    let clip = mid.clip.expect("vertical reveal clip mid");
    assert!(clip.h > 0.0 && clip.h < SIZE.1, "{clip:?}");
    rt.frame(0.09);
    let done = subject(&rt).expect("sidebar list done");
    assert!(near(done.rect.y, BASE.1), "{}", done.rect.y);
    assert!(
        done.clip.is_none() || near(done.clip.unwrap().h, SIZE.1),
        "{:?}",
        done.clip
    );
    assert!(!rt.animating());

    rt.state_mut().on = false;
    rt.frame(1.0 / 60.0);
    rt.frame(0.09);
    let ghost = subject(&rt).expect("sidebar ghost mid");
    assert!(ghost.rect.y > BASE.1, "moves down: {}", ghost.rect.y);
    let clip = ghost.clip.expect("collapsing clip");
    assert!(clip.h > 0.0 && clip.h < SIZE.1, "{clip:?}");
    rt.frame(0.10);
    assert!(subject(&rt).is_none());
    assert!(!rt.animating());
}

#[test]
fn quiet_turn_leave_fades_300ms_then_collapses_280ms() {
    let mut rt = mounted(quiet_turn_leave("chat.turn.4"));
    let p = subject(&rt).expect("quiet turn");
    assert!(near(p.rect.y, BASE.1), "mount is instant: {}", p.rect.y);
    assert_eq!(p.fill.a, 255);
    assert!(!rt.animating(), "no enter animation");

    rt.state_mut().on = false;
    rt.frame(1.0 / 60.0);
    rt.frame(0.15);
    let fading = subject(&rt).expect("quiet fade");
    assert!(
        fading.fill.a > 0 && fading.fill.a < 255,
        "{}",
        fading.fill.a
    );
    let clip = fading.clip.expect("quiet clip");
    assert!(near(clip.h, SIZE.1), "geometry holds: {clip:?}");
    assert!(near(fading.rect.y, BASE.1), "{}", fading.rect.y);
    rt.frame(0.15);
    let faded = subject(&rt).expect("quiet faded");
    assert_eq!(faded.fill.a, 0);
    let clip = faded.clip.expect("quiet clip at 300ms");
    assert!(near(clip.h, SIZE.1), "collapse not started: {clip:?}");
    rt.frame(0.14);
    let collapsing = subject(&rt).expect("quiet collapse");
    assert_eq!(collapsing.fill.a, 0);
    let clip = collapsing.clip.expect("collapsing clip");
    assert!(clip.h > 0.0 && clip.h < SIZE.1, "{clip:?}");
    assert!(
        collapsing.rect.y < BASE.1,
        "gap closes upward: {}",
        collapsing.rect.y
    );
    rt.frame(0.14);
    assert!(subject(&rt).is_none());
    assert!(!rt.animating());
    let rev = rt.scene_revision();
    for _ in 0..10 {
        assert!(!rt.frame(1.0 / 60.0));
    }
    assert_eq!(rt.scene_revision(), rev);
}

#[test]
fn tour_ring_loops_1800ms_and_holds_static_under_reduced_motion() {
    assert_flash_steps(
        "tour ring",
        tour_target_ring(),
        vec![
            (0.0, width_is(SIZE.0 * 0.68)),
            (0.0, border_alpha_is(184)),
            (1.296, width_is(SIZE.0 * 2.4)),
            (1.296, border_alpha_is(0)),
            (1.8, width_is(SIZE.0 * 0.68)),
            (1.8, border_alpha_is(184)),
        ],
    );
    let mut rt = flash_rt(tour_target_ring());
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    let p = flash_subject(&rt);
    assert!(near(p.rect.w, SIZE.0 * 1.28), "{}", p.rect.w);
    assert!((i32::from(p.border_color.a) - 184).abs() <= 2);
    assert!(!rt.animating());
    for _ in 0..5 {
        assert!(!rt.frame(0.2));
    }
}

#[test]
fn browser_glow_breathes_2400ms_between_055_and_1() {
    assert_flash_steps(
        "browser glow",
        browser_agent_glow(),
        vec![
            (0.0, border_alpha_is(140)),
            (1.2, border_alpha_is(255)),
            (2.4, border_alpha_is(140)),
            (3.6, border_alpha_is(255)),
        ],
    );
    let mut rt = flash_rt(browser_agent_glow());
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    assert_eq!(flash_subject(&rt).border_color.a, 255);
    assert!(!rt.animating());
}

#[test]
fn feature_wall_marquee_loops_36s_shifting_half_its_width() {
    assert_flash_steps(
        "feature marquee",
        feature_marquee(),
        vec![
            (0.0, on_border(|p| near(p.rect.x, BASE.0))),
            (18.0, on_border(|p| near(p.rect.x, BASE.0 - SIZE.0 * 0.25))),
            (36.0, on_border(|p| near(p.rect.x, BASE.0))),
        ],
    );
}

#[test]
fn feature_wall_click_ring_msg_pop_meta_pulse_and_child_card_step() {
    assert_flash_steps(
        "feature click ring",
        feature_click_ring(),
        vec![
            (0.0, width_is(SIZE.0 * 0.4)),
            (0.0, border_alpha_is(230)),
            (0.46, width_is(SIZE.0 * 1.4)),
            (0.46, border_alpha_is(0)),
        ],
    );
    let foreground = Color::rgb(250, 242, 232);
    assert_flash_steps(
        "feature msg pop",
        feature_msg_pop(foreground),
        vec![
            (
                0.0,
                on_border(|p| {
                    p.border_color.r == 180 && p.border_color.g == 83 && p.border_color.b == 9
                }),
            ),
            (
                0.77,
                on_border(|p| p.border_color.r == 180 && p.border_color.g == 83),
            ),
            (
                1.1,
                on_border(move |p| {
                    p.border_color.r == foreground.r && p.border_color.b == foreground.b
                }),
            ),
        ],
    );
    assert_flash_steps(
        "feature meta pulse",
        feature_meta_pulse(),
        vec![
            (
                0.0,
                on_border(|p| p.border_color.r == 220 && near(p.rect.w, SIZE.0)),
            ),
            (
                0.22,
                on_border(|p| p.border_color.g == 163 && near(p.rect.w, SIZE.0 * 1.08)),
            ),
            (
                1.1,
                on_border(|p| p.border_color.g == 163 && near(p.rect.w, SIZE.0)),
            ),
        ],
    );
}

#[test]
fn tab_entry_caret_blinks_850ms_step_end_and_stays_visible_when_reduced() {
    assert_flash_steps(
        "tab caret",
        tab_entry_caret(),
        vec![
            (0.0, border_alpha_is(255)),
            (0.42, border_alpha_is(255)),
            (0.43, border_alpha_is(0)),
            (0.84, border_alpha_is(0)),
            (0.85, border_alpha_is(255)),
        ],
    );
    let mut rt = flash_rt(tab_entry_caret());
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    assert_eq!(flash_subject(&rt).border_color.a, 255);
    assert!(!rt.animating());
}

#[allow(
    clippy::type_complexity,
    reason = "compact table of stepped flash cases"
)]
#[test]
fn onboarding_launch_demo_runs_one_7s_loop_with_stepped_parts() {
    assert_flash_steps(
        "onboarding cursor",
        onboarding_demo_cursor(),
        vec![
            (
                0.0,
                on_border(|p| near(p.rect.x, BASE.0) && near(p.rect.y, BASE.1)),
            ),
            (
                1.82,
                on_border(|p| near(p.rect.w, SIZE.0 * 0.82) && p.rect.x < BASE.0),
            ),
            (
                3.99,
                on_border(|p| near(p.rect.x, BASE.0 - 110.0) && near(p.rect.y, BASE.1 - 28.0)),
            ),
            (
                7.0,
                on_border(|p| near(p.rect.x, BASE.0) && near(p.rect.y, BASE.1)),
            ),
        ],
    );
    let accent = Color::rgb(90, 140, 250);
    let cases: Vec<(&str, Flash, Vec<(f32, u8)>)> = vec![
        (
            "menu",
            onboarding_demo_menu(),
            vec![
                (0.0, 0),
                (1.80, 0),
                (1.95, 255),
                (3.85, 255),
                (3.98, 0),
                (7.0, 0),
            ],
        ),
        (
            "alt",
            onboarding_demo_alt(),
            vec![(0.0, 0), (2.20, 0), (2.40, 255), (3.00, 255), (3.15, 0)],
        ),
        (
            "new-tab",
            onboarding_demo_new_tab(),
            vec![(0.0, 0), (3.90, 0), (4.10, 255), (6.50, 255), (6.65, 0)],
        ),
        (
            "terminal",
            onboarding_demo_terminal(),
            vec![(0.0, 0), (3.90, 0), (4.10, 255), (6.50, 255), (6.65, 0)],
        ),
        (
            "messages",
            onboarding_demo_messages(),
            vec![
                (0.0, 255),
                (1.85, 255),
                (1.95, 0),
                (6.55, 0),
                (6.62, 255),
                (7.0, 255),
            ],
        ),
    ];
    for (name, flash, steps) in cases {
        let mut rt = flash_rt(flash);
        let mut elapsed = 0.0_f32;
        for (at, alpha) in steps {
            if at > elapsed {
                rt.frame(at - elapsed);
                elapsed = at;
            }
            let p = flash_subject(&rt);
            assert!(
                (i32::from(p.border_color.a) - i32::from(alpha)).abs() <= 2,
                "{name} at {at}: {} vs {alpha}",
                p.border_color.a
            );
        }
    }
    // Plus slides left by the collapsed new-tab pill's 90 px box and 4 px gap.
    let mut rt = flash_rt(onboarding_demo_plus_slide());
    let mut elapsed = 0.0_f32;
    for (at, shift) in [
        (1.0, -94.0_f32),
        (2.0, -94.0),
        (4.0, 0.0),
        (5.0, 0.0),
        (6.8, -94.0),
    ] {
        rt.frame(at - elapsed);
        elapsed = at;
        let p = flash_subject(&rt);
        assert!(
            near(p.rect.x, BASE.0 + shift),
            "plus slide at {at}: {} vs {}",
            p.rect.x,
            BASE.0 + shift
        );
    }
    let mut rt = flash_rt(onboarding_demo_plus_slide());
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    assert!(near(flash_subject(&rt).rect.x, BASE.0 - 94.0));
    assert!(!rt.animating());
    let mut rt = flash_rt(onboarding_demo_messages());
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    assert_eq!(flash_subject(&rt).border_color.a, 0);
    assert!(!rt.animating());
    // Plus and picked row tint the background: check the colour at their peaks.
    let mut rt = flash_rt(onboarding_demo_plus(accent));
    rt.frame(2.0);
    let p = flash_subject(&rt);
    assert_eq!(
        (p.border_color.r, p.border_color.g, p.border_color.b),
        (90, 140, 250)
    );
    rt.frame(2.05);
    assert_eq!(flash_subject(&rt).border_color.a, 0);
    let mut rt = flash_rt(onboarding_demo_picked_row(accent));
    rt.frame(3.6);
    let p = flash_subject(&rt);
    assert_eq!(
        (p.border_color.r, p.border_color.g, p.border_color.b),
        (90, 140, 250)
    );
    rt.frame(0.38);
    assert_eq!(flash_subject(&rt).border_color.a, 0);

    // Reduced motion: static cursor at translate(130px, 112px), menu visible, picked row accent.
    let mut rt = flash_rt(onboarding_demo_cursor());
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    let p = flash_subject(&rt);
    assert!(near(p.rect.x, BASE.0 - 110.0) && near(p.rect.y, BASE.1 - 28.0));
    assert!(!rt.animating());
    let mut rt = flash_rt(onboarding_demo_menu());
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    assert_eq!(flash_subject(&rt).border_color.a, 255);
    let mut rt = flash_rt(onboarding_demo_picked_row(accent));
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    let p = flash_subject(&rt);
    assert_eq!(
        (p.border_color.r, p.border_color.g, p.border_color.b),
        (90, 140, 250)
    );
}

#[test]
fn feature_child_card_enters_in_the_view_and_then_the_window_idles() {
    let dir = super::super::temp_dir("child-enter");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    assert!(state.apply_scene("feature-wall"));
    let mut rt = Runtime::new(state, crate::view::view, (1512.0, 982.0), Env::default());
    rt.frame(0.0);
    rt.state_mut_clean()
        .feature_wall_select(crate::state::FeatureStep::Agents);
    rt.mark_dirty();
    rt.frame(1.0 / 60.0);
    // The agents step adds the child card: 260 ms ease-out, opacity 0 and translateY(4px).
    let sample = |rt: &Runtime<State>| -> (f32, u8) {
        let range = rt
            .scene()
            .enters
            .iter()
            .find(|r| {
                rt.scene()
                    .texts
                    .get(r.texts.start as usize)
                    .is_some_and(|t| t.rect.y > 450.0 && t.rect.h == 20.0)
            })
            .expect("the child card enter");
        let text = rt
            .scene()
            .texts
            .get(range.texts.start as usize)
            .expect("child card text");
        (text.rect.y, text.color.a)
    };
    let (y0, a0) = sample(&rt);
    assert_eq!(a0, 0, "child card starts transparent");
    rt.frame(0.13);
    let (y1, a1) = sample(&rt);
    assert!((150..=230).contains(&a1), "half-way alpha {a1}");
    assert!(y1 < y0 && y1 > y0 - 4.0, "half-way slide {y0} -> {y1}");
    rt.frame(0.14);
    let (y2, a2) = sample(&rt);
    assert_eq!(a2, 255);
    assert!((y2 - (y0 - 4.0)).abs() <= 0.6, "{y2} vs {}", y0 - 4.0);
    rt.frame(0.1);
    assert_eq!(sample(&rt), (y2, a2), "settled after 260 ms");
}

#[test]
fn repeating_overlays_return_to_idle_after_closing() {
    for scene in ["tour", "motion-feature-agents"] {
        let dir = super::super::temp_dir(scene);
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(state.apply_scene(scene));
        let mut rt = Runtime::new(state, crate::view::view, (1512.0, 982.0), Env::default());
        rt.frame(0.0);
        assert!(
            rt.animating(),
            "{scene}: the repeating loop runs while open"
        );
        if scene == "tour" {
            rt.state_mut_clean().tour_skip();
        } else {
            rt.state_mut_clean().close_feature_wall();
        }
        rt.mark_dirty();
        for _ in 0..45 {
            rt.frame(1.0 / 60.0);
        }
        assert!(!rt.animating(), "{scene}: idle after closing");
        let revision = rt.scene_revision();
        let repaints = (0..60).filter(|_| rt.frame(1.0 / 60.0)).count();
        assert!(
            repaints <= 3,
            "{scene}: {repaints} repaints in one idle second"
        );
        assert_eq!(rt.scene_revision() - revision, repaints as u64);
    }
}
