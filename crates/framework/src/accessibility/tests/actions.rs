//! Platform actions reach the runtime and the app's handlers.

use accesskit::{
    Action, ActionData, ActionRequest, NodeId, Point, TextPosition, TextSelection, TreeId,
};
use lumen_input::KeyInput;
use lumen_ui::{Color, Cx, El, Env, Runtime, Size, col, row};

use super::id_by_key;
use crate::accessibility::{AccessTree, TreeInput, apply_action};

#[derive(Default)]
struct App {
    clicked: u32,
    volume: i32,
    name: String,
}

fn view(state: &App, _: &mut Cx<App>) -> El {
    col()
        .size_px(300.0, 300.0)
        .child(
            row()
                .key("go")
                .role("button")
                .label("Go")
                .focusable(true)
                .size_px(80.0, 20.0)
                .on_press(|s: &mut App| s.clicked += 1),
        )
        .child(
            row()
                .key("volume")
                .role("slider")
                .label("Volume")
                .focusable(true)
                .size_px(80.0, 20.0)
                .on_adjust(|s: &mut App, delta| s.volume += delta * 5),
        )
        .child(
            row()
                .key("strip")
                .scroll_x()
                .scroll_content_width(500.0)
                .size(Size::Fixed(100.0), Size::Fixed(30.0)),
        )
        .child(
            El::text_input("name", state.name.clone(), 14.0, Color::rgb(1, 1, 1))
                .on_input(|s: &mut App, v: &str| s.name = v.to_owned()),
        )
}

fn setup() -> (Runtime<App>, AccessTree, accesskit::TreeUpdate) {
    let mut rt = Runtime::new(App::default(), view, (300.0, 300.0), Env::default());
    rt.frame(0.0);
    let mut tree = AccessTree::default();
    let update = tree.full(&TreeInput {
        scene: rt.scene(),
        focused_key: None,
        window_px: (300, 300),
        scale: 1.0,
        title: None,
    });
    (rt, tree, update)
}

fn request(
    update: &accesskit::TreeUpdate,
    key: &str,
    action: Action,
    data: Option<ActionData>,
) -> ActionRequest {
    ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: id_by_key(update, key),
        data,
    }
}

#[test]
fn click_focus_and_blur_drive_the_runtime() {
    let (mut rt, tree, update) = setup();
    assert!(apply_action(
        &mut rt,
        &tree,
        &request(&update, "go", Action::Click, None)
    ));
    assert_eq!(rt.state().clicked, 1);
    assert!(apply_action(
        &mut rt,
        &tree,
        &request(&update, "volume", Action::Focus, None)
    ));
    assert_eq!(rt.focused_key(), Some("volume"));
    assert!(apply_action(
        &mut rt,
        &tree,
        &request(&update, "volume", Action::Blur, None)
    ));
    assert_eq!(rt.focused_key(), None);
}

#[test]
fn actions_for_unknown_nodes_and_trees_are_refused() {
    let (mut rt, tree, update) = setup();
    let mut stray = request(&update, "go", Action::Click, None);
    stray.target_node = NodeId(12345);
    assert!(!apply_action(&mut rt, &tree, &stray));
    let mut other_tree = request(&update, "go", Action::Click, None);
    other_tree.target_tree = TreeId(accesskit::Uuid::from_u128(7));
    assert!(!apply_action(&mut rt, &tree, &other_tree));
    assert_eq!(rt.state().clicked, 0);
    // The root has no key.
    let mut root = request(&update, "go", Action::Click, None);
    root.target_node = NodeId(0);
    assert!(!apply_action(&mut rt, &tree, &root));
}

#[test]
fn increment_and_decrement_reach_the_adjust_handler() {
    let (mut rt, tree, update) = setup();
    assert!(apply_action(
        &mut rt,
        &tree,
        &request(&update, "volume", Action::Increment, None)
    ));
    assert!(apply_action(
        &mut rt,
        &tree,
        &request(&update, "volume", Action::Increment, None)
    ));
    assert!(apply_action(
        &mut rt,
        &tree,
        &request(&update, "volume", Action::Decrement, None)
    ));
    assert_eq!(rt.state().volume, 5);
    assert!(
        !apply_action(
            &mut rt,
            &tree,
            &request(&update, "go", Action::Increment, None)
        ),
        "no handler"
    );
}

#[test]
fn scroll_actions_move_the_container() {
    let (mut rt, tree, update) = setup();
    assert!(apply_action(
        &mut rt,
        &tree,
        &request(&update, "strip", Action::ScrollRight, None)
    ));
    assert_eq!(rt.scroll_offset_x("strip"), lumen_ui::SCROLL_LINE_PX);
    assert!(apply_action(
        &mut rt,
        &tree,
        &request(&update, "strip", Action::ScrollLeft, None)
    ));
    assert_eq!(rt.scroll_offset_x("strip"), 0.0);
    let to = ActionData::SetScrollOffset(Point { x: 250.0, y: 0.0 });
    assert!(apply_action(
        &mut rt,
        &tree,
        &request(&update, "strip", Action::SetScrollOffset, Some(to))
    ));
    assert_eq!(rt.scroll_offset_x("strip"), 250.0);
}

#[test]
fn set_value_and_selection_edit_the_text_input() {
    let (mut rt, tree, update) = setup();
    let value = ActionData::Value("안녕하세요".into());
    assert!(apply_action(
        &mut rt,
        &tree,
        &request(&update, "name", Action::SetValue, Some(value))
    ));
    assert_eq!(rt.state().name, "안녕하세요", "the app's on_input ran");
    // Select characters 1..3 through the run node, then replace them.
    let run = update
        .nodes
        .iter()
        .find(|(_, node)| node.role() == accesskit::Role::TextRun)
        .map(|(id, _)| *id)
        .expect("text run");
    let selection = TextSelection {
        anchor: TextPosition {
            node: run,
            character_index: 1,
        },
        focus: TextPosition {
            node: run,
            character_index: 3,
        },
    };
    let mut select = request(
        &update,
        "name",
        Action::SetTextSelection,
        Some(ActionData::SetTextSelection(selection)),
    );
    select.target_node = id_by_key(&update, "name");
    assert!(apply_action(&mut rt, &tree, &select));
    assert_eq!(
        rt.text_selection("name"),
        Some((3, 9)),
        "characters map to byte offsets"
    );
    let replace = ActionData::Value("X".into());
    assert!(apply_action(
        &mut rt,
        &tree,
        &request(&update, "name", Action::ReplaceSelectedText, Some(replace))
    ));
    assert_eq!(rt.state().name, "안X세요");
    assert!(rt.input_key(&KeyInput::Backspace));
}
