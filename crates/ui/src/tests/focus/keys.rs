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
fn focused_key_without_press_does_not_activate() {
    #[derive(Default)]
    struct State {
        presses: u32,
    }
    fn view(_: &State, _: &mut Cx<State>) -> El {
        col().w_full().h_full().child(
            el().key("button")
                .role("button")
                .focusable(true)
                .size_px(80.0, 30.0)
                .on_press(|s: &mut State| s.presses += 1),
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
    assert!(!rt.activate_focused());
    assert_eq!(rt.state().presses, 0);
    rt.focus_next();
    assert!(rt.activate_focused());
    assert_eq!(rt.state().presses, 1);

    fn view_plain(_: &State, _: &mut Cx<State>) -> El {
        col().w_full().h_full().child(
            el().key("plain")
                .role("button")
                .focusable(true)
                .size_px(80.0, 30.0),
        )
    }
    let mut plain = Runtime::new(
        State::default(),
        view_plain,
        (120.0, 60.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    plain.frame(0.0);
    plain.focus_next();
    assert_eq!(plain.focused_key(), Some("plain"));
    assert!(!plain.activate_focused());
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

#[test]
fn activate_key_invokes_only_pressable_hits_and_marks_dirty() {
    #[derive(Default)]
    struct State {
        clicks: u32,
    }
    fn view(s: &State, _: &mut Cx<State>) -> El {
        col()
            .w_full()
            .h_full()
            .child(
                el().key("pressable")
                    .role("button")
                    .size_px(80.0, 30.0)
                    .on_press(|s: &mut State| s.clicks += 1),
            )
            .child(el().key("plain").role("label").size_px(80.0, 30.0))
            .child(
                el().key("focus-only")
                    .role("button")
                    .focusable(true)
                    .size_px(80.0, 30.0),
            )
            .child(text(format!("clicks={}", s.clicks)))
    }
    let mut rt = Runtime::new(
        State::default(),
        view,
        (120.0, 120.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    assert!(!rt.is_dirty());
    assert!(!rt.activate_key("missing"));
    assert!(!rt.activate_key("plain"));
    assert!(!rt.activate_key("focus-only"));
    assert!(!rt.activate_key(""));
    assert_eq!(rt.state().clicks, 0);
    assert!(!rt.is_dirty());

    assert!(rt.activate_key("pressable"));
    assert_eq!(rt.state().clicks, 1);
    assert!(rt.is_dirty());
    rt.frame(0.0);
    assert!(rt.tree_text().contains("clicks=1"));
    assert!(rt.activate_key("pressable"));
    assert_eq!(rt.state().clicks, 2);
}

#[test]
fn focus_key_by_key_focuses_only_focusable_hits() {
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
                    .size_px(80.0, 30.0)
                    .on_press(|_: &mut State| {}),
            )
            .child(el().key("plain").role("label").size_px(80.0, 30.0))
            .child(
                el().key("two")
                    .role("text")
                    .focusable(true)
                    .size_px(80.0, 30.0),
            )
    }
    let mut rt = Runtime::new(
        State::default(),
        view,
        (120.0, 120.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    assert!(!rt.is_dirty());
    assert!(!rt.focus_key_by_key("missing"));
    assert!(!rt.focus_key_by_key("plain"));
    assert!(!rt.focus_key_by_key(""));
    assert_eq!(rt.focused_key(), None);
    assert!(!rt.focus_visible());
    assert!(!rt.is_dirty());

    assert!(rt.focus_key_by_key("one"));
    assert_eq!(rt.focused_key(), Some("one"));
    assert!(rt.focus_visible());
    assert!(rt.is_dirty());
    rt.frame(0.0);
    assert!(rt.accessibility_tree().contains("key=one role=button"));
    assert!(rt.accessibility_tree().contains("focused=true"));

    assert!(rt.focus_key_by_key("two"));
    assert_eq!(rt.focused_key(), Some("two"));
    assert!(rt.focus_visible());
    rt.frame(0.0);
    assert!(!rt.activate_focused());
}
