#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::bool_assert_comparison,
    clippy::default_constructed_unit_structs,
    reason = "tests unwrap and compare booleans literally"
)]

use crate::el::{El, col, el, row};
use crate::geometry::{Color, Size};
use crate::runtime::{Cx, Env, Runtime};

#[test]
fn hit_at_returns_topmost_target_and_hover_tracks_changes() {
    #[derive(Default)]
    struct State;
    fn view(_: &State, _: &mut Cx<State>) -> El {
        col()
            .w_full()
            .h_full()
            .child(
                el().key("under")
                    .role("text")
                    .size_px(100.0, 100.0)
                    .absolute(0.0, 0.0),
            )
            .child(
                el().key("over")
                    .size_px(100.0, 100.0)
                    .absolute(0.0, 0.0)
                    .on_press(|_: &mut State| {}),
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
    let hit = rt.hit_at(10.0, 10.0);
    assert_eq!(
        hit.as_ref().and_then(|info| info.key.as_deref()),
        Some("over")
    );
    assert!(hit.as_ref().is_some_and(|info| info.press));
    assert_eq!(rt.hit_at(190.0, 190.0), None);
    assert!(rt.pointer_move(10.0, 10.0));
    assert_eq!(rt.hovered(), Some("over"));
    assert!(rt.is_dirty());
    rt.frame(0.0);
    assert!(!rt.is_dirty());
    assert!(!rt.pointer_move(20.0, 20.0));
    assert!(!rt.is_dirty());
    assert!(rt.pointer_move(190.0, 190.0));
    assert_eq!(rt.hovered(), None);
    assert!(rt.is_dirty());
    assert_eq!(rt.pointer_position(), Some((190.0, 190.0)));
}

#[test]
fn pointer_move_falls_back_to_topmost_keyed_hit() {
    #[derive(Default)]
    struct State;
    fn view(_: &State, _: &mut Cx<State>) -> El {
        col().w_full().h_full().child(
            el().key("plain")
                .role("text")
                .size_px(100.0, 100.0)
                .absolute(0.0, 0.0),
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
    assert!(rt.pointer_move(10.0, 10.0));
    assert_eq!(rt.hovered(), Some("plain"));
    let hit = rt.hit_at(10.0, 10.0);
    assert_eq!(
        hit.as_ref().and_then(|info| info.role.as_deref()),
        Some("text")
    );
    assert!(rt.clear_hover());
    assert_eq!(rt.hovered(), None);
    assert!(!rt.clear_hover());
}

#[test]
fn higher_layer_wins_hit_and_click_even_when_drawn_earlier() {
    #[derive(Default)]
    struct State {
        modal: u32,
        under: u32,
    }
    fn view(_: &State, _: &mut Cx<State>) -> El {
        col()
            .w_full()
            .h_full()
            .child(
                el().key("modal")
                    .layer(1)
                    .size_px(100.0, 100.0)
                    .absolute(0.0, 0.0)
                    .on_press(|s: &mut State| s.modal += 1),
            )
            .child(
                el().key("under")
                    .size_px(200.0, 200.0)
                    .absolute(0.0, 0.0)
                    .on_press(|s: &mut State| s.under += 1),
            )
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
    assert_eq!(
        rt.hit_at(10.0, 10.0).and_then(|hit| hit.key),
        Some("modal".to_owned())
    );
    assert!(rt.pointer_move(10.0, 10.0));
    assert_eq!(rt.hovered(), Some("modal"));
    rt.pointer_down(10.0, 10.0);
    rt.pointer_up(10.0, 10.0);
    assert_eq!((rt.state().modal, rt.state().under), (1, 0));
    rt.pointer_down(150.0, 150.0);
    rt.pointer_up(150.0, 150.0);
    assert_eq!((rt.state().modal, rt.state().under), (1, 1));
}

#[test]
fn pointer_press_visual_cancel_and_release_without_press() {
    #[derive(Default)]
    struct State {
        clicks: u32,
    }
    fn view(_: &State, _: &mut Cx<State>) -> El {
        col().w_full().h_full().child(
            el().key("btn")
                .role("button")
                .size_px(80.0, 30.0)
                .on_press(|s: &mut State| s.clicks += 1),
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
    let (x, y) = rt.find("btn").unwrap();
    rt.pointer_up(x, y);
    assert_eq!(rt.state().clicks, 0);

    rt.pointer_down(x, y);
    assert!(rt.is_dirty());
    rt.frame(0.0);
    assert!(!rt.is_dirty());
    rt.cancel_press();
    assert!(rt.is_dirty());
    rt.pointer_up(x, y);
    assert_eq!(rt.state().clicks, 0);

    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    assert_eq!(rt.state().clicks, 1);
}

#[test]
fn clear_hover_clears_pointer_position() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        col()
            .w_full()
            .h_full()
            .child(el().key("target").size_px(20.0, 20.0))
    }
    let mut rt = Runtime::new(
        (),
        view,
        (50.0, 50.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    assert!(rt.pointer_move(5.0, 5.0));
    assert_eq!(rt.pointer_position(), Some((5.0, 5.0)));
    assert!(rt.clear_hover());
    assert_eq!(rt.pointer_position(), None);
}

#[test]
fn higher_layer_interactive_target_blocks_lower_hover_and_press() {
    #[derive(Default)]
    struct State {
        base_presses: u32,
    }
    fn view(_: &State, _: &mut Cx<State>) -> El {
        col()
            .w_full()
            .h_full()
            .child(
                el().key("base")
                    .role("button")
                    .focusable(true)
                    .size_px(100.0, 100.0)
                    .absolute(0.0, 0.0)
                    .on_press(|s: &mut State| s.base_presses += 1),
            )
            .child(
                // Keyless modal scrim absorbs pointer input on a higher layer.
                el().size_px(100.0, 100.0)
                    .layer(1)
                    .absolute(0.0, 0.0)
                    .on_press(|_: &mut State| {}),
            )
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
    assert_eq!(rt.hit_at(10.0, 10.0).and_then(|info| info.key), None);
    assert_eq!(rt.pointer_move(10.0, 10.0), false);
    assert_eq!(rt.hovered(), None);
    rt.pointer_down(10.0, 10.0);
    rt.pointer_up(10.0, 10.0);
    assert_eq!(rt.state().base_presses, 0);
    assert!(!rt.focus_next());
    assert!(!rt.has_focusable());
}

#[test]
fn keyed_button_inside_keyless_press_container_still_fires() {
    #[derive(Default)]
    struct State {
        keyless: u32,
        keyed: u32,
    }
    fn view(_: &State, _: &mut Cx<State>) -> El {
        col().w_full().h_full().child(
            el().size_px(120.0, 80.0)
                .absolute(0.0, 0.0)
                .on_press(|s: &mut State| s.keyless += 1)
                .child(
                    el().key("child")
                        .role("button")
                        .size_px(40.0, 20.0)
                        .absolute(10.0, 10.0)
                        .on_press(|s: &mut State| s.keyed += 1),
                ),
        )
    }
    let mut rt = Runtime::new(
        State::default(),
        view,
        (120.0, 80.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt.pointer_down(20.0, 20.0);
    rt.pointer_up(20.0, 20.0);
    assert_eq!((rt.state().keyless, rt.state().keyed), (0, 1));
    // Clicking the keyless container does not panic or fire an unkeyed handler.
    rt.pointer_down(100.0, 70.0);
    rt.pointer_up(100.0, 70.0);
    assert_eq!((rt.state().keyless, rt.state().keyed), (0, 1));
}

#[test]
fn passive_layer_or_child_does_not_mask_parent_press_or_hover() {
    #[derive(Default)]
    struct State {
        presses: u32,
    }
    fn view(_: &State, _: &mut Cx<State>) -> El {
        col()
            .w_full()
            .h_full()
            .child(
                row()
                    .key("row")
                    .role("button")
                    .size_px(100.0, 60.0)
                    .absolute(0.0, 0.0)
                    .on_press(|s: &mut State| s.presses += 1)
                    .child(el().key("row.label").role("label").size_px(100.0, 60.0)),
            )
            .child(
                // Passive tooltip overlay: must not mask the pressable row.
                el().key("tooltip")
                    .size_px(100.0, 60.0)
                    .layer(1)
                    .absolute(0.0, 0.0),
            )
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
    assert_eq!(
        rt.hit_at(10.0, 10.0).and_then(|info| info.key),
        Some("row".to_owned())
    );
    assert!(rt.pointer_move(10.0, 10.0));
    assert_eq!(rt.hovered(), Some("row"));
    rt.pointer_down(10.0, 10.0);
    rt.pointer_up(10.0, 10.0);
    assert_eq!(rt.state().presses, 1);
}

#[test]
fn hover_highlight_ignores_inactive_layer_after_modal_opens() {
    #[derive(Default)]
    struct State {
        modal: bool,
    }
    fn view(s: &State, _: &mut Cx<State>) -> El {
        let mut root = col().w_full().h_full().child(
            el().key("base")
                .role("button")
                .size_px(80.0, 30.0)
                .absolute(0.0, 0.0)
                .on_press(|_: &mut State| {}),
        );
        if s.modal {
            root = root.child(
                el().key("modal.item")
                    .role("button")
                    .focusable(true)
                    .layer(1)
                    .size_px(80.0, 30.0)
                    .absolute(100.0, 0.0)
                    .on_press(|_: &mut State| {}),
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
    assert!(rt.pointer_move(10.0, 10.0));
    assert_eq!(rt.hovered(), Some("base"));
    rt.state_mut().modal = true;
    rt.frame(0.0);
    assert_eq!(rt.scene().hits.iter().map(|h| h.layer).max(), Some(1));
    let hover_fill = if rt.theme().dark {
        Color::rgba(255, 255, 255, 8)
    } else {
        Color::rgba(0, 0, 0, 8)
    };
    assert!(!rt.scene().rects.iter().any(|rect| rect.fill == hover_fill));
}

#[test]
fn hover_recomputes_when_target_disappears_under_pointer() {
    #[derive(Default)]
    struct State {
        show: bool,
    }
    fn view(s: &State, _: &mut Cx<State>) -> El {
        let mut root = col().w_full().h_full();
        if s.show {
            root = root.child(
                el().key("btn")
                    .role("button")
                    .size_px(60.0, 30.0)
                    .absolute(0.0, 0.0)
                    .on_press(|_: &mut State| {}),
            );
        }
        root
    }
    let mut rt = Runtime::new(
        State { show: true },
        view,
        (100.0, 100.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    assert!(rt.pointer_move(10.0, 10.0));
    assert_eq!(rt.hovered(), Some("btn"));
    rt.state_mut().show = false;
    rt.frame(0.0);
    assert_eq!(rt.hovered(), None);
    rt.state_mut().show = true;
    rt.frame(0.0);
    assert_eq!(rt.hovered(), Some("btn"));
}

#[test]
fn nested_clip_hit_test_and_layers_respect_ancestors() {
    #[derive(Default)]
    struct St;
    fn view(_: &St, _: &mut Cx<St>) -> El {
        // 100x100 clipped box holding a 400-tall row; the row only hits inside the box.
        El::column()
            .size(Size::Fixed(200.0), Size::Fixed(200.0))
            .child(
                El::column()
                    .size(Size::Fixed(100.0), Size::Fixed(100.0))
                    .clip()
                    .child(
                        El::column()
                            .size(Size::Fixed(50.0), Size::Fixed(50.0))
                            .clip()
                            .child(
                                El::row()
                                    .size(Size::Fixed(300.0), Size::Fixed(300.0))
                                    .key("inner")
                                    .focusable(true),
                            ),
                    ),
            )
    }
    let mut rt = Runtime::new(St, view, (200.0, 200.0), Env::default());
    rt.frame(0.0);
    assert_eq!(
        rt.hit_at(10.0, 10.0).and_then(|h| h.key),
        Some("inner".into())
    );
    // Inside the 100x100 grandparent but outside the 50x50 parent: no hit.
    assert_eq!(rt.hit_at(75.0, 75.0).and_then(|h| h.key), None);
    assert_eq!(rt.hit_at(150.0, 10.0).and_then(|h| h.key), None);
}

#[test]
fn pointer_down_exposes_and_paints_the_pressed_target() {
    #[derive(Default)]
    struct St;
    fn view(_: &St, _: &mut Cx<St>) -> El {
        col()
            .child(
                El::row()
                    .key("a")
                    .size_px(80.0, 30.0)
                    .on_press(|_: &mut St| {}),
            )
            .child(
                El::row()
                    .key("b")
                    .size_px(80.0, 30.0)
                    .on_press(|_: &mut St| {}),
            )
    }
    let mut rt = Runtime::new(St, view, (200.0, 100.0), Env::default());
    rt.pointer_move(10.0, 10.0);
    rt.frame(0.0);
    assert_eq!(rt.pressed_key(), None);
    rt.pointer_down(10.0, 10.0);
    rt.frame(0.0);
    assert_eq!(rt.pressed_key(), Some("a"));
    // Pressed tint is stronger than hover.
    assert!(rt.scene().rects.last().unwrap().fill.a >= 20);
    // Held while the pointer leaves the button: the pressed tint stays on it.
    rt.pointer_move(10.0, 50.0);
    rt.frame(0.0);
    let tints: Vec<u8> = rt
        .scene()
        .rects
        .iter()
        .filter(|r| r.rect == crate::geometry::Rect::new(0.0, 0.0, 80.0, 30.0))
        .map(|r| r.fill.a)
        .collect();
    assert!(
        tints.contains(&20),
        "pressed target still tinted: {tints:?}"
    );
    rt.pointer_up(10.0, 50.0);
    rt.frame(0.0);
    assert_eq!(rt.pressed_key(), None);
    assert!(rt.scene().rects.iter().all(|r| r.fill.a < 20));
}
