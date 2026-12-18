#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use crate::KeyInput;
use crate::window::ime::{focus_lost_preedit_clear, ime_inputs};
use crate::window::wheel::{WheelDelta, route_wheel, scroll_key_for};
use lumen_ui::{Cx, El, Env, Runtime, ScrollKey, col, row};
use winit::dpi::PhysicalPosition;
use winit::event::{Ime, MouseScrollDelta};

#[derive(Default)]
struct App;

fn view(_: &App, _: &mut Cx<App>) -> El {
    col().w_full().h_full().child(
        row()
            .key("code")
            .focusable(true)
            .scroll_x()
            .size_px(100.0, 40.0)
            .scroll_content_width(300.0),
    )
}

fn runtime() -> Runtime<App> {
    let mut rt = Runtime::new(App, view, (300.0, 200.0), Env::default());
    rt.frame(0.0);
    rt
}

fn line(x: f32, y: f32) -> WheelDelta {
    WheelDelta::from_winit(MouseScrollDelta::LineDelta(x, y), 2.0)
}

#[test]
fn wheel_delta_is_logical_px_at_every_scale() {
    for scale in [1.0_f32, 2.0, 3.0] {
        // Mouse wheel: 40 logical px per line regardless of scale.
        let l = WheelDelta::from_winit(MouseScrollDelta::LineDelta(1.0, -2.0), scale);
        assert_eq!((l.dx, l.dy), (40.0, -80.0), "scale {scale}");
        // Trackpad: physical px in, logical px out; 120 physical = 120/scale.
        let p = WheelDelta::from_winit(
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(60.0, -120.0)),
            scale,
        );
        assert_eq!(
            (p.dx, p.dy),
            (60.0 / scale, -120.0 / scale),
            "scale {scale}"
        );
    }
    // The same finger travel scrolls the same logical distance on 1x and 2x.
    let one = WheelDelta::from_winit(
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 50.0)),
        1.0,
    );
    let two = WheelDelta::from_winit(
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 100.0)),
        2.0,
    );
    assert_eq!(one, two);
}

#[test]
fn invalid_scale_and_non_finite_deltas_are_neutral() {
    let bad_scale = WheelDelta::from_winit(
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(30.0, -20.0)),
        f32::NAN,
    );
    assert_eq!((bad_scale.dx, bad_scale.dy), (30.0, -20.0));
    let zero_scale = WheelDelta::from_winit(
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(30.0, -20.0)),
        0.0,
    );
    assert_eq!(zero_scale.dy, -20.0);
    let nan = WheelDelta::from_winit(
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(f64::NAN, f64::INFINITY)),
        2.0,
    );
    assert_eq!((nan.dx, nan.dy), (0.0, 0.0));
    let nan_line = WheelDelta::from_winit(MouseScrollDelta::LineDelta(f32::NAN, 1.0), 2.0);
    assert_eq!((nan_line.dx, nan_line.dy), (0.0, 40.0));
}

#[test]
fn inertia_end_with_no_travel_changes_nothing() {
    // winit reports momentum as `Moved` deltas and closes with `Ended`
    // carrying no travel; a zero wheel neither scrolls nor reaches the app.
    let mut rt = runtime();
    let ended = WheelDelta::from_winit(
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 0.0)),
        2.0,
    );
    let route = route_wheel(&mut rt, (20.0, 20.0), ended, false);
    assert!(!route.scrolled);
    assert_eq!(route.app_delta, None);
}

#[test]
fn horizontal_wheel_scrolls_the_container_and_withholds_the_app() {
    let mut rt = runtime();
    // winit sign: negative x = content moves left = scroll toward the end.
    let route = route_wheel(&mut rt, (20.0, 20.0), line(-1.0, 0.0), false);
    assert!(route.scrolled);
    assert_eq!(route.app_delta, None);
    assert_eq!(rt.scroll_offset_x("code"), 40.0);
}

#[test]
fn vertical_wheel_without_shift_goes_to_the_app_unchanged() {
    let mut rt = runtime();
    let route = route_wheel(&mut rt, (20.0, 20.0), line(0.0, -1.0), false);
    assert!(!route.scrolled);
    assert_eq!(route.app_delta, Some(-40.0));
    assert_eq!(rt.scroll_offset_x("code"), 0.0);
}

#[test]
fn shift_wheel_scrolls_horizontally_and_falls_back_to_the_app() {
    let mut rt = runtime();
    // Over the scroller: vertical travel becomes horizontal.
    let over = route_wheel(&mut rt, (20.0, 20.0), line(0.0, -1.0), true);
    assert!(over.scrolled);
    assert_eq!(over.app_delta, None);
    assert_eq!(rt.scroll_offset_x("code"), 40.0);
    // Elsewhere nothing can scroll: the app still gets the vertical delta.
    let away = route_wheel(&mut rt, (250.0, 150.0), line(0.0, -1.0), true);
    assert!(!away.scrolled);
    assert_eq!(away.app_delta, Some(-40.0));
    // At the limit the container does not consume; the app does.
    let mut rt = runtime();
    rt.set_scroll_x("code", 200.0);
    let end = route_wheel(&mut rt, (20.0, 20.0), line(0.0, -1.0), true);
    assert!(!end.scrolled);
    assert_eq!(end.app_delta, Some(-40.0));
}

#[test]
fn diagonal_trackpad_gesture_prefers_the_dominant_axis() {
    let mut rt = runtime();
    // Mostly horizontal: container scrolls, vertical jitter is dropped.
    let route = route_wheel(
        &mut rt,
        (20.0, 20.0),
        WheelDelta { dx: -30.0, dy: 4.0 },
        false,
    );
    assert!(route.scrolled);
    assert_eq!(route.app_delta, None);
    // Mostly vertical with a little x: both are served.
    let route = route_wheel(
        &mut rt,
        (20.0, 20.0),
        WheelDelta { dx: -3.0, dy: 30.0 },
        false,
    );
    assert!(route.scrolled);
    assert_eq!(route.app_delta, Some(30.0));
}

#[test]
fn zero_wheel_does_nothing() {
    let mut rt = runtime();
    let route = route_wheel(&mut rt, (20.0, 20.0), line(0.0, 0.0), true);
    assert!(!route.scrolled);
    assert_eq!(route.app_delta, None);
}

#[test]
fn scroll_keys_map_only_horizontal_navigation() {
    assert_eq!(scroll_key_for(&KeyInput::Left), Some(ScrollKey::Left));
    assert_eq!(scroll_key_for(&KeyInput::Right), Some(ScrollKey::Right));
    assert_eq!(scroll_key_for(&KeyInput::Home), Some(ScrollKey::Home));
    assert_eq!(scroll_key_for(&KeyInput::End), Some(ScrollKey::End));
    assert_eq!(scroll_key_for(&KeyInput::Up), None);
    assert_eq!(scroll_key_for(&KeyInput::Enter), None);
    assert_eq!(scroll_key_for(&KeyInput::Text("a".into())), None);
}

#[test]
fn focused_scroller_consumes_arrow_keys_only_when_focused() {
    let mut rt = runtime();
    assert!(!rt.scroll_focused(ScrollKey::Right));
    assert!(rt.focus_next());
    rt.frame(0.0);
    assert!(rt.scroll_focused(scroll_key_for(&KeyInput::Right).unwrap()));
    assert_eq!(rt.scroll_offset_x("code"), 40.0);
}

#[test]
fn ime_events_translate_and_track_the_composition() {
    let mut active = false;
    assert_eq!(ime_inputs(Ime::Enabled, &mut active), None);
    assert_eq!(
        ime_inputs(Ime::Preedit("ㅎ".into(), Some((0, 3))), &mut active),
        Some(KeyInput::Preedit("ㅎ".into()))
    );
    assert!(active);
    // winit clears the preedit right before a commit.
    assert_eq!(
        ime_inputs(Ime::Preedit(String::new(), None), &mut active),
        Some(KeyInput::Preedit(String::new()))
    );
    assert!(!active);
    assert_eq!(
        ime_inputs(Ime::Commit("한".into()), &mut active),
        Some(KeyInput::Text("한".into()))
    );
    // An empty commit inserts nothing.
    assert_eq!(ime_inputs(Ime::Commit(String::new()), &mut active), None);
    // Disabling mid-composition clears it.
    ime_inputs(Ime::Preedit("あ".into(), None), &mut active);
    assert!(active);
    assert_eq!(
        ime_inputs(Ime::Disabled, &mut active),
        Some(KeyInput::Preedit(String::new()))
    );
    assert!(!active);
}

#[test]
fn losing_focus_clears_a_live_composition_once() {
    let mut active = true;
    assert_eq!(
        focus_lost_preedit_clear(&mut active),
        Some(KeyInput::Preedit(String::new()))
    );
    assert!(!active);
    assert_eq!(focus_lost_preedit_clear(&mut active), None);
}
