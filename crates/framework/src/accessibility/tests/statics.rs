//! Painted text without an element behind it still reaches the tree: a chat paragraph, a code
//! line, a status caption.

use super::{by_key, id_by_key, node};
use accesskit::{
    Action, ActionData, ActionRequest, NodeId, Role, TextPosition, TextSelection, TreeId,
};
use lumen_ui::{AccessInfo, Color, El, Runtime, Size, col, row};

use crate::accessibility::{AccessTree, TreeInput, apply_action};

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
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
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
    let rt = run((), view);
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
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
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
    let rt = run((), view);
    let (update, _) = build(&rt);
    // "Send" belongs to the button's name; "Build finished" is the card's label; only the
    // detail line is new information.
    assert_eq!(labels(&update), ["3 warnings"]);
}

#[test]
fn styled_pieces_on_one_line_read_as_one_sentence() {
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
        col().size_px(300.0, 200.0).child(
            row()
                .key("line")
                .label("Note")
                .size(Size::Fixed(300.0), Size::Fixed(20.0))
                .child(El::text("Run ", 14.0, ink()))
                .child(El::mono("cargo test", 14.0, ink()))
                .child(El::text(" now", 14.0, ink())),
        )
    }
    let rt = run((), view);
    let (update, _) = build(&rt);
    assert_eq!(labels(&update), ["Run cargo test now"]);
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
fn clipped_out_text_is_not_exposed() {
    use lumen_ui::{Rect, Scene, TextPrimitive};
    let mut scene = Scene::default();
    let mut gone = TextPrimitive::new(Rect::new(0.0, 0.0, 100.0, 20.0), "hidden", 14.0, ink());
    gone.clip = Some(Rect::new(200.0, 200.0, 10.0, 10.0));
    let shown = TextPrimitive::new(Rect::new(0.0, 40.0, 100.0, 20.0), "shown", 14.0, ink());
    let off = TextPrimitive::new(
        Rect::new(900.0, 40.0, 100.0, 20.0),
        "offscreen",
        14.0,
        ink(),
    );
    scene = scene.with_texts(vec![gone, shown, off]);
    let update = super::build_tree_update(&scene, None, (400, 300), 1.0);
    assert_eq!(labels(&update), ["shown"]);
}

#[test]
fn a_multiline_value_gets_one_run_per_line() {
    use lumen_ui::Scene;
    let mut field = super::hit(
        Some("note"),
        0.0,
        0.0,
        280.0,
        90.0,
        Some("multiline"),
        Some("Note"),
    );
    field.focusable = true;
    let value = "one\ntwo words\n";
    field.access = Some(
        AccessInfo::default()
            .with_value(value)
            .with_selection(5, value.len())
            .with_multiline(true)
            .into(),
    );
    let scene = Scene::default().with_hits(vec![field]);
    let update = super::build_tree_update(&scene, Some("note"), (400, 300), 1.0);
    let field = by_key(&update, "note");
    assert_eq!(field.value(), Some(value));
    let runs: Vec<NodeId> = field.children().to_vec();
    assert_eq!(
        runs.len(),
        3,
        "two lines and the empty line the caret can sit on"
    );
    assert_eq!(node(&update, runs[0]).value(), Some("one\n"));
    assert_eq!(node(&update, runs[1]).value(), Some("two words\n"));
    assert_eq!(node(&update, runs[1]).word_starts(), &[0, 4]);
    assert_eq!(node(&update, runs[2]).value(), Some(""));
    let selection = field.text_selection().unwrap();
    assert_eq!(
        selection.anchor,
        TextPosition {
            node: runs[1],
            character_index: 1
        }
    );
    assert_eq!(
        selection.focus,
        TextPosition {
            node: runs[2],
            character_index: 0
        }
    );
    // The runs share the field's height in line order.
    let tops: Vec<f64> = runs
        .iter()
        .map(|id| node(&update, *id).bounds().unwrap().y0)
        .collect();
    assert!(tops.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn selection_actions_address_runs_of_a_long_line() {
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
        col().size_px(300.0, 200.0).child(
            El::text_input("note", "", 14.0, ink()).size(Size::Fixed(280.0), Size::Fixed(30.0)),
        )
    }
    let mut rt = run((), view);
    assert!(rt.request_focus("note"));
    rt.frame(0.0);
    let long = format!("{} {}", "a".repeat(150), "b".repeat(150));
    assert!(rt.access_set_value("note", &long));
    rt.frame(0.0);
    let (update, tree) = build(&rt);
    let runs: Vec<NodeId> = by_key(&update, "note").children().to_vec();
    assert_eq!(runs.len(), 2, "a 301-character line is cut at the gap");
    let request = ActionRequest {
        action: Action::SetTextSelection,
        target_tree: TreeId::ROOT,
        target_node: id_by_key(&update, "note"),
        data: Some(ActionData::SetTextSelection(TextSelection {
            anchor: TextPosition {
                node: runs[1],
                character_index: 2,
            },
            focus: TextPosition {
                node: runs[1],
                character_index: 5,
            },
        })),
    };
    assert!(apply_action(&mut rt, &tree, &request));
    assert_eq!(rt.text_selection("note"), Some((153, 156)));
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

#[test]
fn editing_an_app_owned_field_types_the_value_as_keys() {
    use crate::accessibility::text_keys;
    use lumen_input::KeyInput;
    fn view(_: &(), _: &mut lumen_ui::Cx<()>) -> El {
        col().size_px(300.0, 200.0).child(
            row()
                .key("composer")
                .role("multiline")
                .label("Message")
                .focusable(true)
                .access(AccessInfo::default().with_value("draft"))
                .size_px(280.0, 60.0),
        )
    }
    let mut rt = run((), view);
    let (update, tree) = build(&rt);
    let request = |action, text: &str| ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: id_by_key(&update, "composer"),
        data: Some(ActionData::Value(text.into())),
    };
    assert_eq!(
        text_keys(&mut rt, &tree, &request(Action::SetValue, "new text")),
        Some(vec![KeyInput::SelectAll, KeyInput::Text("new text".into())])
    );
    assert_eq!(rt.focused_key(), Some("composer"));
    assert_eq!(
        text_keys(&mut rt, &tree, &request(Action::SetValue, "")),
        Some(vec![KeyInput::SelectAll, KeyInput::Backspace])
    );
    assert_eq!(
        text_keys(&mut rt, &tree, &request(Action::ReplaceSelectedText, "x")),
        Some(vec![KeyInput::Text("x".into())])
    );
    assert_eq!(
        text_keys(&mut rt, &tree, &request(Action::Click, "x")),
        None
    );
}
