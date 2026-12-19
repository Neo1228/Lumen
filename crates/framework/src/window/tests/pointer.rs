use crate::CursorKind;
use crate::window::pointer::{
    cursor_kind_for, deliver_pointer_move, ime_area_for_focus, is_text_role, resize_direction_at,
    role_for_key,
};
use lumen_ui::Scene;
use lumen_ui::{HitTarget, Rect as LogicalRect};
use winit::window::ResizeDirection;

fn hit(key: &str, layer: u8, role: Option<&str>) -> HitTarget {
    let mut target = HitTarget::new(LogicalRect::new(0.0, 0.0, 10.0, 10.0))
        .with_key(key)
        .with_layer(layer);
    target.role = role.map(Into::into);
    target
}

#[test]
fn cursor_kind_prefers_text_and_resize_over_press() {
    assert_eq!(
        cursor_kind_for(Some("resize.left"), Some("text"), true),
        CursorKind::ResizeHorizontal
    );
    assert_eq!(
        cursor_kind_for(Some("input.composer"), Some("search"), true),
        CursorKind::Text
    );
    assert_eq!(
        cursor_kind_for(Some("field"), Some("textbox"), false),
        CursorKind::Text
    );
    assert_eq!(
        cursor_kind_for(Some("canvas"), Some("canvas"), false),
        CursorKind::Crosshair
    );
    assert_eq!(
        cursor_kind_for(Some("button"), Some("button"), true),
        CursorKind::Pointer
    );
    assert_eq!(
        cursor_kind_for(Some("label"), Some("label"), false),
        CursorKind::Default
    );
    assert_eq!(cursor_kind_for(None, None, false), CursorKind::Default);
}

#[test]
fn cursor_kind_maps_page_link_role_to_pointer() {
    assert_eq!(
        cursor_kind_for(Some("browser.viewport"), Some("link"), false),
        CursorKind::Pointer
    );
    assert_eq!(
        cursor_kind_for(Some("browser.viewport"), Some("pointer"), false),
        CursorKind::Pointer
    );
}

#[test]
fn cursor_kind_is_axis_aware_for_resize_seams() {
    assert_eq!(
        cursor_kind_for(Some("resize.left"), Some("splitter"), false),
        CursorKind::ResizeHorizontal
    );
    assert_eq!(
        cursor_kind_for(Some("resize.right"), Some("splitter"), false),
        CursorKind::ResizeHorizontal
    );
    assert_eq!(
        cursor_kind_for(None, Some("splitter-vertical"), false),
        CursorKind::ResizeVertical
    );
    assert_eq!(
        cursor_kind_for(None, Some("splitter-horizontal"), false),
        CursorKind::ResizeHorizontal
    );
    assert_eq!(
        cursor_kind_for(Some("resize.split.row.2"), None, false),
        CursorKind::ResizeVertical
    );
    assert_eq!(
        cursor_kind_for(Some("resize.split.col.2"), None, false),
        CursorKind::ResizeHorizontal
    );
}

#[test]
fn window_edge_zones_cover_borders_and_corners() {
    let at = |x, y| resize_direction_at(x, y, 400.0, 300.0, 5.0);
    assert_eq!(at(2.0, 150.0), Some(ResizeDirection::West));
    assert_eq!(at(398.0, 150.0), Some(ResizeDirection::East));
    assert_eq!(at(200.0, 1.0), Some(ResizeDirection::North));
    assert_eq!(at(200.0, 299.0), Some(ResizeDirection::South));
    assert_eq!(at(1.0, 1.0), Some(ResizeDirection::NorthWest));
    assert_eq!(at(399.0, 1.0), Some(ResizeDirection::NorthEast));
    assert_eq!(at(1.0, 299.0), Some(ResizeDirection::SouthWest));
    assert_eq!(at(399.0, 299.0), Some(ResizeDirection::SouthEast));
    assert_eq!(at(200.0, 150.0), None);
    assert_eq!(at(-1.0, 150.0), None);
    assert_eq!(at(f32::NAN, 1.0), None);
    assert_eq!(resize_direction_at(1.0, 1.0, 0.0, 0.0, 5.0), None);
    // Tiny window: every point is an edge, never panics.
    assert!(resize_direction_at(2.0, 2.0, 6.0, 6.0, 5.0).is_some());
}

#[test]
fn text_roles_include_all_input_aliases() {
    for role in [
        "text",
        "input",
        "textbox",
        "multiline",
        "search",
        "password",
        "email",
        "number",
        "URL-Input",
    ] {
        assert!(is_text_role(role), "{role}");
    }
    for role in ["button", "label", "switch", "slider", "canvas"] {
        assert!(!is_text_role(role), "{role}");
    }
}

#[test]
fn role_lookup_respects_layer_priority() {
    let mut low = hit("field", 0, Some("text"));
    low.key = Some("field".into());
    let high = hit("field", 1, Some("button"));
    let scene = Scene::default().with_hits(vec![high, low]);
    assert_eq!(role_for_key(&scene, "field"), Some("button"));
    assert_eq!(role_for_key(&scene, "missing"), None);
}

#[test]
fn ime_area_only_for_focused_text_roles_on_top_layer() {
    let mut text = hit("field", 0, Some("input"));
    text.rect = LogicalRect::new(5.0, 6.0, 100.0, 20.0);
    let mut overlay = hit("field", 1, Some("input"));
    overlay.rect = LogicalRect::new(50.0, 60.0, 80.0, 18.0);
    let button = hit("btn", 0, Some("button"));
    let scene = Scene::default().with_hits(vec![text.clone(), button, overlay]);
    assert_eq!(
        ime_area_for_focus(&scene, Some("field")),
        Some(LogicalRect::new(50.0, 60.0, 80.0, 18.0))
    );
    assert_eq!(ime_area_for_focus(&scene, Some("btn")), None);
    assert_eq!(ime_area_for_focus(&scene, Some("missing")), None);
    assert_eq!(ime_area_for_focus(&scene, None), None);
    let mut nan = text;
    nan.rect = LogicalRect::new(f32::NAN, 0.0, 10.0, 10.0);
    let scene = Scene::default().with_hits(vec![nan]);
    assert_eq!(ime_area_for_focus(&scene, Some("field")), None);
}

mod pointer_move_dirtiness {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::deliver_pointer_move;
    use lumen_ui::{Cx, El, Env, Runtime, Size, col, el};

    static REBUILDS: AtomicUsize = AtomicUsize::new(0);

    #[derive(Default)]
    struct App {
        pointer: (f32, f32),
        dragging: bool,
    }

    fn view(_: &App, _: &mut Cx<App>) -> El {
        REBUILDS.fetch_add(1, Ordering::SeqCst);
        col().w_full().h_full().child(
            el().key("target")
                .size(Size::Fixed(400.0), Size::Fixed(300.0))
                .on_press(|_: &mut App| {}),
        )
    }

    fn plain(app: &mut App, x: f32, y: f32) {
        app.pointer = (x, y);
    }

    fn tracked(app: &mut App, x: f32, y: f32) -> bool {
        app.pointer = (x, y);
        app.dragging
    }

    /// Drift the pointer through `moves` positions inside one hit target and
    /// count how many times the view is rebuilt by the frames that follow.
    fn rebuilds_for(
        moves: usize,
        plain: Option<fn(&mut App, f32, f32)>,
        changed: Option<fn(&mut App, f32, f32) -> bool>,
        dragging: bool,
    ) -> usize {
        let mut runtime = Runtime::new(
            App {
                dragging,
                ..App::default()
            },
            view,
            (800.0, 600.0),
            Env::default(),
        );
        runtime.pointer_move(10.0, 10.0);
        runtime.frame(0.0);
        REBUILDS.store(0, Ordering::SeqCst);
        for i in 0..moves {
            let (x, y) = (20.0 + i as f32, 30.0);
            deliver_pointer_move(&mut runtime, plain, changed, (x, y));
            assert!(!runtime.pointer_move(x, y), "hover target must not change");
            runtime.frame(0.0);
        }
        if plain.is_some() || changed.is_some() {
            assert_eq!(runtime.state().pointer.0 as usize, 20 + moves - 1);
        }
        REBUILDS.load(Ordering::SeqCst)
    }

    #[test]
    fn pointer_moves_inside_one_target_rebuild_only_when_a_handler_changed_something() {
        // Baseline: the plain callback cannot say whether it changed anything.
        assert_eq!(rebuilds_for(50, Some(plain), None, false), 50);
        // The tracked callback reports "unchanged" while the pointer just drifts.
        assert_eq!(rebuilds_for(50, None, Some(tracked), false), 0);
        // ...and rebuilds on every move that actually drives a drag.
        assert_eq!(rebuilds_for(50, None, Some(tracked), true), 50);
        // No callback at all: nothing to rebuild.
        assert_eq!(rebuilds_for(50, None, None, false), 0);
    }
}

#[test]
fn window_drag_starts_only_on_empty_space_or_the_drag_region() {
    use crate::window::pointer::starts_window_drag;
    use lumen_ui::HitInfo;
    let info = |key: Option<&str>, press: bool| {
        let mut info = HitInfo::new(LogicalRect::new(0.0, 0.0, 10.0, 10.0))
            .with_press(press)
            .with_focusable(press);
        info.key = key.map(str::to_owned);
        info
    };
    assert!(starts_window_drag(None));
    assert!(starts_window_drag(Some(&info(
        Some("titlebar.drag"),
        false
    ))));
    // A tab or button in the band keeps the press for the app.
    assert!(!starts_window_drag(Some(&info(
        Some("tab.session.s1"),
        true
    ))));
    assert!(!starts_window_drag(Some(&info(
        Some("dock.1.tab.terminal"),
        true
    ))));
    // App-drawn caption buttons on Linux and Windows belong to the app, not a window drag.
    for key in ["window.minimize", "window.maximize", "window.close"] {
        assert!(!starts_window_drag(Some(&info(Some(key), true))), "{key}");
    }
    // An unkeyed passive hit (decoration) is still empty space to the OS.
    assert!(!starts_window_drag(Some(&info(None, true))));
    // The drag region itself, if made pressable, is an app target.
    assert!(!starts_window_drag(Some(&info(
        Some("titlebar.drag"),
        true
    ))));
}

#[test]
fn header_double_press_is_detected_within_time_and_slop() {
    use crate::window::pointer::HeaderClicks;
    use std::time::{Duration, Instant};
    let t0 = Instant::now();
    let ms = |n| t0 + Duration::from_millis(n);
    let mut clicks = HeaderClicks::default();
    assert!(!clicks.register(ms(0), (100.0, 10.0)));
    assert!(
        clicks.register(ms(250), (103.0, 12.0)),
        "second press zooms"
    );
    // A third press starts a new pair.
    assert!(!clicks.register(ms(300), (103.0, 12.0)));
    // Too slow, too far, or after a reset: not a double press.
    assert!(!clicks.register(ms(900), (103.0, 12.0)));
    assert!(!clicks.register(ms(1000), (300.0, 12.0)));
    clicks.reset();
    assert!(!clicks.register(ms(1100), (300.0, 12.0)));
}

#[test]
fn click_counter_counts_to_three_within_time_and_slop() {
    use crate::window::pointer::ClickCounter;
    use std::time::{Duration, Instant};
    let t0 = Instant::now();
    let ms = |n| t0 + Duration::from_millis(n);
    let mut c = ClickCounter::default();
    assert_eq!(c.register(ms(0), (10.0, 10.0)), 1);
    assert_eq!(c.register(ms(200), (11.0, 10.0)), 2);
    assert_eq!(c.register(ms(400), (11.0, 12.0)), 3);
    assert_eq!(c.register(ms(600), (11.0, 12.0)), 1, "fourth restarts");
    assert_eq!(c.register(ms(1200), (11.0, 12.0)), 1, "too slow");
    assert_eq!(c.register(ms(1300), (20.0, 12.0)), 1, "too far");
    assert_eq!(c.register(ms(1400), (20.5, 12.0)), 2);
}
