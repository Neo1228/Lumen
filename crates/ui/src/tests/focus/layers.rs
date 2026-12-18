use super::*;

#[test]
fn focus_isolated_to_overlay_layer_and_restored_on_close() {
    #[derive(Default)]
    struct State {
        modal: bool,
        base_presses: u32,
        modal_presses: u32,
    }
    fn view(s: &State, _: &mut Cx<State>) -> El {
        let mut root = col().w_full().h_full().child(
            el().key("base")
                .role("button")
                .focusable(true)
                .size_px(80.0, 30.0)
                .on_press(|s: &mut State| s.base_presses += 1),
        );
        if s.modal {
            root = root.child(
                el().key("modal.item")
                    .role("button")
                    .focusable(true)
                    .layer(1)
                    .size_px(80.0, 30.0)
                    .absolute(0.0, 40.0)
                    .on_press(|s: &mut State| s.modal_presses += 1),
            );
        }
        root
    }
    let mut rt = Runtime::new(
        State::default(),
        view,
        (200.0, 200.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt.focus_next();
    assert_eq!(rt.focused_key(), Some("base"));
    assert!(rt.focus_visible());
    rt.frame(0.0);

    rt.state_mut().modal = true;
    rt.frame(0.0);
    assert_eq!(rt.focused_key(), None);
    assert!(!rt.focus_visible());
    rt.focus_next();
    assert_eq!(rt.focused_key(), Some("modal.item"));
    assert!(rt.focus_visible());
    rt.frame(0.0);
    assert!(rt.activate_focused());
    assert_eq!(rt.state().modal_presses, 1);
    assert_eq!(rt.state().base_presses, 0);

    rt.state_mut().modal = false;
    rt.frame(0.0);
    assert_eq!(rt.focused_key(), Some("base"));
    assert!(rt.focus_visible());
    let ring_color = rt.theme().ring.alpha(128);
    assert!(rt.scene().rects.iter().any(|rect| {
        rect.border_width == 3.0
            && rect.border_color == ring_color
            && rect.rect == rt.presented("base").unwrap()
    }));
    assert!(rt.activate_focused());
    assert_eq!(rt.state().base_presses, 1);
}

#[test]
fn focus_ring_uses_active_layer_duplicate_key() {
    #[derive(Default)]
    struct State;
    fn view(_: &State, _: &mut Cx<State>) -> El {
        col()
            .w_full()
            .h_full()
            .child(
                el().key("dup")
                    .role("button")
                    .focusable(true)
                    .size_px(40.0, 20.0)
                    .absolute(0.0, 0.0)
                    .on_press(|_: &mut State| {}),
            )
            .child(
                el().key("dup")
                    .role("label")
                    .layer(1)
                    .size_px(30.0, 10.0)
                    .absolute(100.0, 100.0),
            )
    }
    let mut rt = Runtime::new(
        State,
        view,
        (200.0, 200.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt.focus_next();
    rt.frame(0.0);
    let ring_color = rt.theme().ring.alpha(128);
    let rings: Vec<_> = rt
        .scene()
        .rects
        .iter()
        .filter(|rect| rect.border_width == 3.0 && rect.border_color == ring_color)
        .collect();
    assert_eq!(rings.len(), 1);
    assert_eq!(rings[0].layer, 0);
    assert_eq!(rings[0].rect, Rect::new(0.0, 0.0, 40.0, 20.0));
}

#[test]
fn focus_order_is_isolated_to_top_layer_and_restored() {
    #[derive(Default)]
    struct St {
        overlay: bool,
    }
    fn view(s: &St, _: &mut Cx<St>) -> El {
        let mut root = El::column()
            .size(Size::Fixed(200.0), Size::Fixed(200.0))
            .child(
                El::row()
                    .size(Size::Fixed(50.0), Size::Fixed(20.0))
                    .key("a")
                    .focusable(true),
            )
            .child(
                El::row()
                    .size(Size::Fixed(50.0), Size::Fixed(20.0))
                    .key("b")
                    .focusable(true),
            );
        if s.overlay {
            root = root.child(
                El::column()
                    .layer(1)
                    .size(Size::Fixed(60.0), Size::Fixed(60.0))
                    .child(
                        El::row()
                            .size(Size::Fixed(50.0), Size::Fixed(20.0))
                            .key("m1")
                            .focusable(true),
                    )
                    .child(
                        El::row()
                            .size(Size::Fixed(50.0), Size::Fixed(20.0))
                            .key("m2")
                            .focusable(true),
                    ),
            );
        }
        root
    }
    let mut rt = Runtime::new(St::default(), view, (200.0, 200.0), Env::default());
    rt.frame(0.0);
    assert!(rt.focus_next());
    assert_eq!(rt.focused_key(), Some("a"));
    rt.state_mut().overlay = true;
    rt.frame(0.0);
    assert!(rt.focus_next());
    let first = rt.focused_key().map(str::to_owned);
    assert!(
        matches!(first.as_deref(), Some("m1") | Some("m2")),
        "{first:?}"
    );
    for _ in 0..4 {
        rt.focus_next();
        assert!(matches!(rt.focused_key(), Some("m1") | Some("m2")));
    }
    rt.state_mut().overlay = false;
    rt.frame(0.0);
    assert_eq!(rt.focused_key(), Some("a"));
}
