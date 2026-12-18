use super::*;

#[test]
fn focus_ring_emitted_only_when_visible_and_pointer_focus_hides_it() {
    #[derive(Default)]
    struct State;
    fn view(_: &State, _: &mut Cx<State>) -> El {
        col()
            .w_full()
            .h_full()
            .child(
                el().key("one")
                    .role("button")
                    .focusable(true)
                    .radius(6.0)
                    .size_px(80.0, 30.0)
                    .on_press(|_: &mut State| {}),
            )
            .child(
                el().key("two")
                    .role("button")
                    .focusable(true)
                    .radius(6.0)
                    .size_px(80.0, 30.0)
                    .on_press(|_: &mut State| {}),
            )
    }
    let mut rt = Runtime::new(
        State::default(),
        view,
        (120.0, 100.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    let ring_color = rt.theme().ring.alpha(128);
    let ring_count = |scene: &Scene| {
        scene
            .rects
            .iter()
            .filter(|rect| {
                rect.border_width == 3.0
                    && rect.border_color == ring_color
                    && rect.fill == Color::TRANSPARENT
                    && rect.corner_radii() == [6.0; 4]
                    && rect.clip.is_none()
                    && rect.layer == 0
            })
            .count()
    };
    assert_eq!(ring_count(rt.scene()), 0);
    rt.focus_next();
    rt.frame(0.0);
    assert_eq!(ring_count(rt.scene()), 1);
    let ring = rt
        .scene()
        .rects
        .iter()
        .find(|rect| rect.border_width == 3.0 && rect.border_color == ring_color)
        .unwrap();
    assert_eq!(ring.rect, rt.presented("one").unwrap());
    rt.set_pointer_focus(10.0, 10.0);
    assert_eq!(rt.focused_key(), Some("one"));
    assert!(!rt.focus_visible());
    rt.frame(0.0);
    assert_eq!(ring_count(rt.scene()), 0);
    rt.focus_next();
    assert_eq!(rt.focused_key(), Some("two"));
    rt.frame(0.0);
    assert_eq!(ring_count(rt.scene()), 1);
    rt.set_pointer_focus(100.0, 90.0);
    assert_eq!(rt.focused_key(), None);
    assert!(!rt.focus_visible());
}

#[test]
fn hover_and_focus_paint_follow_hit_layer_and_clip() {
    #[derive(Default)]
    struct State;
    fn view(_: &State, _: &mut Cx<State>) -> El {
        row().w_full().h_full().clip().child(
            el().key("over")
                .role("button")
                .focusable(true)
                .radius(6.0)
                .layer(1)
                .size_px(200.0, 200.0)
                .absolute(0.0, 0.0)
                .on_press(|_: &mut State| {}),
        )
    }
    let mut rt = Runtime::new(
        State,
        view,
        (100.0, 100.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    let hit = rt
        .scene()
        .hits
        .iter()
        .find(|hit| hit.key.as_deref() == Some("over"))
        .expect("hit present");
    assert_eq!(hit.layer, 1);
    let clip = hit.clip.expect("clipped hit carries clip");
    assert_eq!(clip, Rect::new(0.0, 0.0, 100.0, 100.0));

    assert!(rt.pointer_move(50.0, 50.0));
    rt.frame(0.0);
    let hover = rt
        .scene()
        .rects
        .iter()
        .find(|rect| {
            rect.corner_radii() == [6.0; 4]
                && rect.border_width == 0.0
                && rect.fill == Color::rgba(255, 255, 255, 8)
        })
        .expect("hover fill present");
    assert_eq!(hover.layer, 1);
    assert_eq!(hover.clip, Some(clip));

    rt.focus_next();
    rt.frame(0.0);
    let ring_color = rt.theme().ring.alpha(128);
    let ring = rt
        .scene()
        .rects
        .iter()
        .find(|rect| rect.border_width == 3.0 && rect.border_color == ring_color)
        .expect("focus ring present");
    assert_eq!(ring.layer, 1);
    assert_eq!(ring.clip, Some(clip));
}

#[test]
fn accessibility_tree_is_deterministic_and_marks_focus() {
    #[derive(Default)]
    struct State;
    fn view(_: &State, _: &mut Cx<State>) -> El {
        col().w_full().h_full().child(
            el().key("toggle")
                .role("switch")
                .label("Lights")
                .checked(true)
                .focusable(true)
                .size_px(80.0, 30.0)
                .on_press(|_: &mut State| {}),
        )
    }
    let mut rt = Runtime::new(
        State::default(),
        view,
        (120.0, 60.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt.focus_next();
    let tree = rt.accessibility_tree();
    assert!(tree.starts_with("a11y\n"));
    assert!(tree.contains("key=toggle"));
    assert!(tree.contains("role=switch"));
    assert!(tree.contains("label=\"Lights\""));
    assert!(tree.contains("checked=true"));
    assert!(tree.contains("press=true"));
    assert!(tree.contains("focusable=true"));
    assert!(tree.contains("focused=true"));
    assert_eq!(tree, rt.accessibility_tree());
    rt.clear_focus();
    let unfocused = rt.accessibility_tree();
    assert!(unfocused.contains("focused=false"));
}
