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
