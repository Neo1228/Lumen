use crate::CursorKind;
use crate::window::pointer::{cursor_kind_for, deliver_pointer_move, ime_area_for_focus};
use lumen_ui::Scene;
use lumen_ui::{HitTarget, Rect as LogicalRect};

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
