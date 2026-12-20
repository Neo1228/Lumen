use super::*;
use crate::runtime::FOCUS_REQUEST_FRAMES;

#[derive(Default)]
struct Menu {
    open: bool,
    picked: Vec<&'static str>,
}

fn view(state: &Menu, _: &mut Cx<Menu>) -> El {
    let mut root = col().w_full().h_full().child(
        el().key("invoker")
            .role("button")
            .focusable(true)
            .size_px(80.0, 30.0)
            .on_press(|s: &mut Menu| s.open = true),
    );
    if state.open {
        let mut menu = col()
            .key("menu")
            .role("menu")
            .layer(1)
            .size_px(120.0, 90.0)
            .absolute(0.0, 40.0);
        for (index, name) in ["menu.cut", "menu.copy", "menu.paste"]
            .into_iter()
            .enumerate()
        {
            menu = menu.child(
                el().key(name)
                    .role("menuitem")
                    .focusable(true)
                    .size_px(120.0, 30.0)
                    .on_press(move |s: &mut Menu| {
                        s.picked.push(name);
                        s.open = false;
                    })
                    .label(format!("item {index}")),
            );
        }
        root = root.child(menu);
    }
    root
}

fn runtime() -> Runtime<Menu> {
    let mut rt = Runtime::new(
        Menu::default(),
        view,
        (300.0, 300.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}

#[test]
fn request_focus_moves_focus_at_once_and_shows_the_ring() {
    let mut rt = runtime();
    assert!(rt.request_focus("invoker"));
    assert_eq!(rt.focused_key(), Some("invoker"));
    assert!(rt.focus_visible());
}

#[test]
fn request_focus_for_a_menu_that_is_not_open_yet_lands_when_it_opens() {
    let mut rt = runtime();
    assert!(rt.request_focus("invoker"));
    // The app opens the menu and asks for the first item in the same breath.
    rt.state_mut().open = true;
    assert!(!rt.request_focus("menu.cut"), "target not laid out yet");
    assert!(rt.focus_request_pending());
    rt.frame(0.0);
    assert_eq!(rt.focused_key(), Some("menu.cut"));
    assert!(rt.focus_visible());
    assert!(!rt.focus_request_pending());
    // The a11y text tree reports the same focus.
    assert!(
        rt.accessibility_tree()
            .contains("key=menu.cut role=menuitem")
    );
    assert!(
        rt.accessibility_tree()
            .lines()
            .any(|line| line.contains("key=menu.cut") && line.ends_with("focused=true"))
    );
}

#[test]
fn closing_the_menu_hands_focus_back_to_its_invoker() {
    let mut rt = runtime();
    rt.request_focus("invoker");
    rt.state_mut().open = true;
    rt.request_focus("menu.copy");
    rt.frame(0.0);
    assert_eq!(rt.focused_key(), Some("menu.copy"));
    assert!(rt.activate_focused());
    assert_eq!(rt.state().picked, ["menu.copy"]);
    rt.frame(0.0);
    assert_eq!(rt.focused_key(), Some("invoker"));
    assert!(rt.focus_visible());
}

#[test]
fn a_request_cannot_reach_below_the_active_overlay() {
    let mut rt = runtime();
    rt.state_mut().open = true;
    rt.frame(0.0);
    // The invoker is on the suspended base layer.
    assert!(!rt.request_focus("invoker"));
    for _ in 0..FOCUS_REQUEST_FRAMES {
        rt.state_mut().picked.push("tick");
        rt.frame(0.0);
    }
    assert_ne!(rt.focused_key(), Some("invoker"));
}

#[test]
fn request_focus_by_tree_id_resolves_and_retries_after_next_frame() {
    use crate::{FocusTarget, TreeId};
    let mut rt = runtime();
    assert_eq!(TreeId::from_key("menu.cut"), TreeId::from_key("menu.cut"));
    assert!(rt.request_focus("invoker"));
    assert!(!rt.request_focus_id(TreeId::from_key("menu.cut")));
    assert!(rt.focus_request_pending());
    rt.state_mut().open = true;
    rt.frame(0.0);
    assert_eq!(rt.focused_key(), Some("menu.cut"));
    assert!(rt.focus_visible());
    assert!(!rt.focus_request_pending());

    // The key form remains the canonical request; id form is equivalent.
    rt.state_mut().open = false;
    rt.frame(0.0);
    assert_eq!(rt.focused_key(), Some("invoker"));
    assert!(rt.request_focus_id(TreeId::from_key("invoker")));
    let _ = FocusTarget::Key("invoker".to_owned());
}
