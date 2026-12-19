#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{Color, Cx, El, Env, Runtime, Size, col, el, motion, text, tok, type_};

use crate::app::AppSpec;
use crate::headless::{pump_ticks, sync_theme};

#[derive(Default)]
struct State {
    on: bool,
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let label = text(if s.on { "Lights on" } else { "Lights off" })
        .font(type_::TITLE)
        .color(t.text);
    let knob = el()
        .key("knob")
        .size(Size::Fixed(18.0), Size::Fixed(18.0))
        .radius(9.0)
        .fill(t.knob)
        .absolute(if s.on { 18.0 } else { 2.0 }, 2.0)
        .motion(motion::SNAPPY);
    let switch = el()
        .key("switch")
        .size(Size::Fixed(38.0), Size::Fixed(22.0))
        .radius(11.0)
        .fill(if s.on {
            tok::accent(0, true)
        } else {
            t.control_off
        })
        .on_press(|s: &mut State| s.on = !s.on)
        .child(knob);
    col()
        .w_full()
        .h_full()
        .center()
        .gap(16.0)
        .fill(t.bg)
        .child(label)
        .child(switch)
}

#[test]
fn headless_scene_has_tree_and_hit() {
    let env = Env {
        system_dark: true,
        scale: 1.0,
    };
    let mut rt = Runtime::new(State::default(), view, (320.0, 200.0), env);
    rt.frame(0.0);
    assert!(rt.tree_text().contains("key=switch"));
    assert!(rt.find("switch").is_some());
}

#[test]
fn pump_ticks_runs_until_idle_and_rebuilds() {
    #[derive(Default)]
    struct Pending {
        remaining: u8,
    }
    fn pending_view(s: &Pending, _: &mut Cx<Pending>) -> El {
        El::text(
            if s.remaining == 0 { "done" } else { "busy" },
            14.0,
            Color::rgb(255, 255, 255),
        )
    }
    fn tick(s: &mut Pending) -> bool {
        s.remaining = s.remaining.saturating_sub(1);
        s.remaining > 0
    }
    let spec = AppSpec::new("pending", (120.0, 60.0), Pending::default, pending_view).on_tick(tick);
    let mut rt = Runtime::new(
        Pending { remaining: 3 },
        pending_view,
        (120.0, 60.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    assert_eq!(rt.state().remaining, 3);
    pump_ticks(&spec, &mut rt);
    assert_eq!(rt.state().remaining, 0);
    assert!(!rt.is_dirty());
    assert!(rt.tree_text().contains("Text \"done\""));
}

#[test]
fn pump_ticks_waits_for_settled_work_past_the_polling_budget() {
    #[derive(Default)]
    struct Slow {
        landed: bool,
    }
    fn view(s: &Slow, _: &mut Cx<Slow>) -> El {
        El::text(
            if s.landed { "landed" } else { "working" },
            14.0,
            Color::rgb(255, 255, 255),
        )
    }
    // Work that stays pending for longer than the 500 ms polling budget.
    fn settle(s: &mut Slow, _max: std::time::Duration) -> bool {
        if s.landed {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(700));
        s.landed = true;
        true
    }
    let env = Env {
        system_dark: true,
        scale: 1.0,
    };
    let spec = AppSpec::new("slow", (120.0, 60.0), Slow::default, view)
        .on_tick(|_: &mut Slow| false)
        .busy(|s: &Slow| !s.landed);

    // Without `settle` the pump gives up on busy work when its budget is spent.
    let mut rt = Runtime::new(Slow::default(), view, (120.0, 60.0), env);
    rt.frame(0.0);
    pump_ticks(&spec, &mut rt);
    assert!(rt.tree_text().contains("Text \"working\""));

    // With it the snapshot shows the landed state, however slow the work is.
    let spec = spec.settle(settle);
    let mut rt = Runtime::new(Slow::default(), view, (120.0, 60.0), env);
    rt.frame(0.0);
    pump_ticks(&spec, &mut rt);
    assert!(rt.state().landed);
    assert!(rt.tree_text().contains("Text \"landed\""));
}

#[test]
fn theme_dark_callback_updates_runtime_theme() {
    #[derive(Default)]
    struct State {
        dark: bool,
    }
    fn view(s: &State, _: &mut Cx<State>) -> El {
        let theme = tok::theme(s.dark);
        col().w_full().h_full().fill(theme.bg)
    }
    let spec = AppSpec::new("theme", (120.0, 60.0), State::default, view)
        .theme_dark(|state: &State| state.dark);
    let mut rt = Runtime::new(
        State { dark: false },
        view,
        (120.0, 60.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    assert!(rt.theme().dark);
    sync_theme(&spec, &mut rt);
    assert!(!rt.theme().dark);
    assert!(!rt.env().system_dark);
    rt.frame(0.0);
    assert!(!rt.is_dirty());
    sync_theme(&spec, &mut rt);
    assert!(!rt.is_dirty());
    rt.state_mut().dark = true;
    sync_theme(&spec, &mut rt);
    assert!(rt.theme().dark);
    assert!(rt.env().system_dark);
    rt.frame(0.0);
    assert!(rt.tree_text().contains("Container"));
}

#[test]
fn pump_ticks_rebuilds_after_final_mutating_tick() {
    #[derive(Default)]
    struct Pending {
        remaining: u8,
    }
    fn pending_view(s: &Pending, _: &mut Cx<Pending>) -> El {
        El::text(
            if s.remaining == 0 { "done" } else { "busy" },
            14.0,
            Color::rgb(255, 255, 255),
        )
    }
    fn tick(s: &mut Pending) -> bool {
        s.remaining = s.remaining.saturating_sub(1);
        s.remaining > 0
    }
    let spec = AppSpec::new("pending", (120.0, 60.0), Pending::default, pending_view).on_tick(tick);
    let mut rt = Runtime::new(
        Pending { remaining: 1 },
        pending_view,
        (120.0, 60.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    pump_ticks(&spec, &mut rt);
    assert_eq!(rt.state().remaining, 0);
    assert!(!rt.is_dirty());
    assert!(rt.tree_text().contains("Text \"done\""));
}

mod scroll_script {
    use crate::headless::scroll_event;
    use lumen_ui::{Cx, El, Env, Runtime, col, row};
    use serde_json::json;

    fn view(_: &(), _: &mut Cx<()>) -> El {
        col().w_full().h_full().child(
            row()
                .key("code")
                .scroll_x()
                .size_px(100.0, 40.0)
                .scroll_content_width(300.0),
        )
    }

    #[test]
    fn scroll_events_set_nudge_and_max_the_offset() {
        let mut rt = Runtime::new((), view, (300.0, 200.0), Env::default());
        rt.frame(0.0);
        scroll_event(
            &mut rt,
            &json!({"type": "scroll", "key": "code", "x": 60.0}),
        )
        .unwrap();
        assert_eq!(rt.scroll_offset_x("code"), 60.0);
        scroll_event(&mut rt, &json!({"key": "code", "by": -20.0})).unwrap();
        assert_eq!(rt.scroll_offset_x("code"), 40.0);
        scroll_event(&mut rt, &json!({"key": "code", "end": true})).unwrap();
        assert_eq!(rt.scroll_offset_x("code"), 200.0);
        assert!(scroll_event(&mut rt, &json!({"key": "nope", "x": 1.0})).is_err());
        assert!(scroll_event(&mut rt, &json!({"x": 1.0})).is_err());
        assert!(scroll_event(&mut rt, &json!({"key": "code"})).is_err());
    }
}

#[test]
fn app_announcements_are_drained_in_order_once() {
    #[derive(Default)]
    struct Announcing {
        queue: Vec<crate::Announce>,
        drains: usize,
    }
    fn quiet_view(_: &Announcing, _: &mut Cx<Announcing>) -> El {
        text("quiet").font(type_::BODY)
    }
    fn announce(state: &mut Announcing) -> Vec<crate::Announce> {
        state.drains += 1;
        std::mem::take(&mut state.queue)
    }
    let spec =
        AppSpec::new("announce", (120.0, 60.0), Announcing::default, quiet_view).announce(announce);
    let mut rt = Runtime::new(
        Announcing {
            queue: vec![
                crate::Announce::new("one", false),
                crate::Announce::new("two", true),
            ],
            drains: 0,
        },
        quiet_view,
        (120.0, 60.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    super::super::headless::pump_ticks_for_test(&spec, &mut rt);
    let notes = rt.take_announcements();
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].text, "one");
    assert!(!notes[0].assertive);
    assert_eq!(notes[1].text, "two");
    assert!(notes[1].assertive);
    assert_eq!(rt.state().drains, 1, "one drain per pump");
    // Nothing new the second time: no duplicate announcement.
    super::super::headless::pump_ticks_for_test(&spec, &mut rt);
    assert!(rt.take_announcements().is_empty());
}

#[test]
fn empty_announcement_callback_is_a_noop() {
    #[derive(Default)]
    struct Silent;
    fn silent_view(_: &Silent, _: &mut Cx<Silent>) -> El {
        text("silent").font(type_::BODY)
    }
    fn silent(_: &mut Silent) -> Vec<crate::Announce> {
        Vec::new()
    }
    let spec = AppSpec::new("silent", (120.0, 60.0), || Silent, silent_view).announce(silent);
    let mut rt = Runtime::new(
        Silent,
        silent_view,
        (120.0, 60.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    super::super::headless::pump_ticks_for_test(&spec, &mut rt);
    assert!(rt.take_announcements().is_empty());
    assert!(!rt.is_dirty(), "an empty queue does not dirty the frame");
}

#[test]
fn app_spec_focus_read_receives_current_focus_each_sync() {
    use std::cell::RefCell;
    thread_local! {
        static SEEN: RefCell<Vec<Option<String>>> = const { RefCell::new(Vec::new()) };
    }
    #[derive(Default)]
    struct App {
        want: bool,
    }
    fn view(_state: &App, _: &mut Cx<App>) -> El {
        col().w_full().h_full().child(
            el().key("target")
                .role("button")
                .focusable(true)
                .size_px(40.0, 20.0)
                .on_press(|state: &mut App| state.want = true),
        )
    }
    fn request(state: &mut App) -> Option<crate::FocusRequest> {
        state
            .want
            .then(|| crate::FocusRequest::Key("target".to_owned()))
    }
    fn read(_: &mut App, focused: Option<&str>) {
        SEEN.with(|seen| seen.borrow_mut().push(focused.map(str::to_owned)));
    }
    let spec = AppSpec::new("focus-read", (120.0, 60.0), App::default, view)
        .focus_request(request)
        .focus_read(read);
    let mut rt = Runtime::new(App::default(), view, (120.0, 60.0), Env::default());
    rt.frame(0.0);
    rt.state_mut().want = true;
    // The headless pump applies the request, rebuilds, then reads focus.
    crate::headless::pump_ticks_for_test(&spec, &mut rt);
    assert_eq!(rt.focused_key(), Some("target"));
    assert!(SEEN.with(|seen| {
        seen.borrow()
            .iter()
            .any(|key| key.as_deref() == Some("target"))
    }));
}
