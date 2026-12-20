use super::*;

#[test]
fn focus_traversal_skips_non_focusable_dedupes_and_wraps() {
    #[derive(Default)]
    struct State {
        presses: u32,
    }
    fn view(s: &State, _: &mut Cx<State>) -> El {
        let _ = s;
        col()
            .w_full()
            .h_full()
            .child(
                el().key("plain")
                    .role("text")
                    .size_px(40.0, 20.0)
                    .on_press(|_: &mut State| {}),
            )
            .child(
                el().key("a")
                    .role("button")
                    .label("Alpha")
                    .focusable(true)
                    .size_px(40.0, 20.0)
                    .on_press(|s: &mut State| s.presses += 1),
            )
            .child(
                el().key("b")
                    .role("button")
                    .label("Beta")
                    .focusable(true)
                    .size_px(40.0, 20.0),
            )
            .child(
                el().key("a")
                    .role("button")
                    .label("Alpha duplicate")
                    .focusable(true)
                    .size_px(40.0, 20.0),
            )
            .child(el().focusable(true).size_px(40.0, 20.0))
    }
    let env = Env {
        system_dark: true,
        scale: 1.0,
    };
    let mut rt = Runtime::new(State::default(), view, (200.0, 200.0), env);
    rt.frame(0.0);
    assert_eq!(rt.focused_key(), None);
    assert!(!rt.focus_visible());
    rt.focus_next();
    assert_eq!(rt.focused_key(), Some("a"));
    assert!(rt.focus_visible());
    assert!(rt.is_dirty());
    rt.frame(0.0);
    assert!(rt.activate_focused());
    assert_eq!(rt.state().presses, 1);
    rt.focus_next();
    assert_eq!(rt.focused_key(), Some("b"));
    rt.focus_next();
    assert_eq!(rt.focused_key(), Some("a"));
    rt.focus_previous();
    assert_eq!(rt.focused_key(), Some("b"));
    rt.clear_focus();
    assert_eq!(rt.focused_key(), None);
    assert!(!rt.focus_visible());
    rt.focus_previous();
    assert_eq!(rt.focused_key(), Some("b"));
    rt.focus_previous();
    assert_eq!(rt.focused_key(), Some("a"));
}

#[test]
fn focus_clears_when_focused_key_disappears() {
    #[derive(Default)]
    struct State {
        enabled: bool,
    }
    fn view(s: &State, _: &mut Cx<State>) -> El {
        let mut root = col().w_full().h_full();
        if s.enabled {
            root = root.child(
                el().key("button")
                    .role("button")
                    .focusable(true)
                    .size_px(80.0, 30.0),
            );
        }
        root
    }
    let mut rt = Runtime::new(
        State { enabled: true },
        view,
        (120.0, 60.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt.focus_next();
    assert_eq!(rt.focused_key(), Some("button"));
    rt.state_mut().enabled = false;
    rt.frame(0.0);
    assert_eq!(rt.focused_key(), None);
    assert!(!rt.focus_visible());
}
