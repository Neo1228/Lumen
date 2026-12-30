//! Painted text without an element behind it still reaches the tree: a chat paragraph, a code
//! line, a status caption.

use super::{by_key, node};
use accesskit::Role;
use lumen_ui::{AccessInfo, Color, El, Runtime, col, row};

use crate::accessibility::{AccessTree, TreeInput};

/// Non-`Copy` state for views that read none.
struct Stateless;

fn run<S: 'static>(state: S, view: fn(&S, &mut lumen_ui::Cx<S>) -> El) -> Runtime<S> {
    let mut rt = Runtime::new(state, view, (400.0, 300.0), lumen_ui::Env::default());
    rt.frame(0.0);
    rt
}

fn build<S: 'static>(rt: &Runtime<S>) -> (accesskit::TreeUpdate, AccessTree) {
    let mut tree = AccessTree::default();
    let update = tree.full(&TreeInput {
        scene: rt.scene(),
        focused_key: rt.focused_key(),
        window_px: (400, 300),
        scale: 1.0,
        title: Some("Test"),
    });
    (update, tree)
}

fn labels(update: &accesskit::TreeUpdate) -> Vec<String> {
    update
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Label)
        .filter_map(|(_, node)| node.label().map(str::to_owned))
        .collect()
}

fn ink() -> Color {
    Color::rgb(10, 10, 10)
}

#[test]
fn a_message_container_exposes_its_text_as_labels_in_reading_order() {
    fn view(_: &Stateless, _: &mut lumen_ui::Cx<Stateless>) -> El {
        col().size_px(300.0, 200.0).child(
            col()
                .key("msg")
                .role("listitem")
                .label("Assistant message")
                .size_px(280.0, 60.0)
                .child(El::text("First paragraph of the answer.", 14.0, ink()).size_px(250.0, 19.0))
                .child(El::text("Second paragraph.", 14.0, ink()).size_px(250.0, 19.0)),
        )
    }
    let rt = run(Stateless, view);
    let (update, _) = build(&rt);
    assert_eq!(
        labels(&update),
        ["First paragraph of the answer.", "Second paragraph."]
    );
    // AT-SPI and UI Automation take a Label's name from the value, so static text carries it
    // in both places.
    let values: Vec<_> = update
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Label)
        .filter_map(|(_, node)| node.value().map(str::to_owned))
        .collect();
    assert_eq!(
        values,
        ["First paragraph of the answer.", "Second paragraph."]
    );
    let msg = by_key(&update, "msg");
    let kids: Vec<_> = msg.children().iter().map(|id| node(&update, *id)).collect();
    assert_eq!(kids.len(), 2);
    assert!(kids.iter().all(|kid| kid.role() == Role::Label));
    assert!(kids[0].bounds().unwrap().y0 < kids[1].bounds().unwrap().y0);
}

#[test]
fn text_inside_a_named_control_is_not_read_twice() {
    fn view(_: &Stateless, _: &mut lumen_ui::Cx<Stateless>) -> El {
        col()
            .size_px(300.0, 200.0)
            .child(
                row()
                    .key("send")
                    .role("button")
                    .label("Send")
                    .on_press(|_: &mut ()| {})
                    .size_px(80.0, 24.0)
                    .child(El::text("Send", 14.0, ink())),
            )
            .child(
                col()
                    .key("card")
                    .label("Build finished")
                    .size_px(200.0, 40.0)
                    .child(El::text("Build finished", 14.0, ink()).size_px(150.0, 19.0))
                    .child(El::text("3 warnings", 12.0, ink()).size_px(150.0, 16.0)),
            )
    }
    let rt = run(Stateless, view);
    let (update, _) = build(&rt);
    // "Send" belongs to the button's name; "Build finished" is the card's label; only the
    // detail line is new information.
    assert_eq!(labels(&update), ["3 warnings"]);
}

#[test]
fn a_changed_paragraph_changes_the_signature_and_updates_the_node() {
    use crate::accessibility::tree_signature;
    #[allow(
        clippy::ptr_arg,
        reason = "the view signature takes the state by reference"
    )]
    fn view(text: &String, _: &mut lumen_ui::Cx<String>) -> El {
        col().size_px(300.0, 200.0).child(
            col()
                .key("stream")
                .label("Reply")
                .size_px(280.0, 40.0)
                .child(El::text(text.clone(), 14.0, ink()).size_px(250.0, 19.0)),
        )
    }
    let mut rt = run("Hel".to_owned(), view);
    let sig = |rt: &Runtime<String>| tree_signature(rt.scene(), None, (400, 300), 1.0, None);
    let before = sig(&rt);
    let mut tree = AccessTree::default();
    let first = tree.update(&tree_input(&rt));
    assert!(first.nodes.iter().any(|(_, n)| n.label() == Some("Hel")));
    rt.state_mut().push_str("lo, world");
    rt.mark_dirty();
    rt.frame(0.0);
    assert_ne!(sig(&rt), before);
    let second = tree.update(&tree_input(&rt));
    let changed: Vec<_> = second
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::Label)
        .collect();
    assert_eq!(changed.len(), 1, "only the streamed label is resent");
    assert_eq!(changed[0].1.label(), Some("Hello, world"));
    assert_eq!(
        changed[0].0,
        first
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::Label)
            .unwrap()
            .0,
        "same id"
    );
}

fn tree_input<S: 'static>(rt: &Runtime<S>) -> TreeInput<'_> {
    TreeInput {
        scene: rt.scene(),
        focused_key: rt.focused_key(),
        window_px: (400, 300),
        scale: 1.0,
        title: None,
    }
}

#[test]
fn a_password_field_never_exposes_its_characters() {
    use lumen_ui::Scene;
    let mut field = super::hit(
        Some("pw"),
        0.0,
        0.0,
        200.0,
        24.0,
        Some("password"),
        Some("Password"),
    );
    field.focusable = true;
    field.access = Some(
        AccessInfo::default()
            .with_value("hunter2")
            .with_selection(7, 7)
            .into(),
    );
    let scene = Scene::default().with_hits(vec![field]);
    let update = super::build_tree_update(&scene, Some("pw"), (400, 300), 1.0);
    let node_pw = by_key(&update, "pw");
    assert_eq!(node_pw.value(), Some("•••••••"));
    let run = node(&update, node_pw.children()[0]);
    assert_eq!(run.value(), Some("•••••••"));
    assert!(
        !update
            .nodes
            .iter()
            .any(|(_, n)| n.value().is_some_and(|v| v.contains("hunter")))
    );
}
