//! Reported line boxes, the caret on them, and wheel-like scrolling.

use accesskit::{Action, ActionRequest, Role, TreeId, TreeUpdate};
use lumen_ui::{AccessInfo, Cx, El, Env, Runtime, TextLine, TextLines, col, row};

use super::id_by_key;
use crate::accessibility::{AccessTree, TreeInput, wheel_step};

/// "한글 🎉\nab" on two reported lines, the caret after "a".
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the runtime's view signature"
)]
fn view((): &(), _: &mut Cx<()>) -> El {
    let value = "한글 🎉\nab";
    let line = |range: std::ops::Range<usize>, y: f32| TextLine {
        range,
        anchor: Some("body".to_owned()),
        x: 8.0,
        y,
        h: 20.0,
    };
    let caret = value.len() - 1;
    col().size_px(300.0, 300.0).child(
        col()
            .key("field")
            .role("textbox")
            .label("Field")
            .access(
                AccessInfo::default()
                    .with_wheel_scroll()
                    .with_value(value)
                    .with_selection(caret, caret)
                    .with_multiline(true)
                    .with_text_lines(TextLines {
                        lines: vec![line(0..12, 0.0), line(12..14, 20.0)],
                        font_size: 13.0,
                        window: true,
                        holds_caret: true,
                        ..TextLines::default()
                    }),
            )
            .size_px(200.0, 100.0)
            .child(row().key("body").size_px(200.0, 100.0)),
    )
}

fn setup() -> (Runtime<()>, AccessTree, TreeUpdate) {
    let mut rt = Runtime::new((), view, (300.0, 300.0), Env::default());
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

#[test]
fn reported_lines_place_the_caret_and_the_characters() {
    let (_, _, update) = setup();
    let id = id_by_key(&update, "field");
    assert_eq!(update.focus, id, "the app holds the caret here");
    let field = &update.nodes.iter().find(|(node, _)| *node == id).unwrap().1;
    let runs: Vec<_> = update
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::TextRun)
        .collect();
    assert_eq!(runs.len(), 2);
    let (first, second) = (&runs[0].1, &runs[1].1);
    assert_eq!(first.value(), Some("한글 🎉\n"));
    assert_eq!(first.character_lengths(), [3, 3, 1, 4, 1]);
    let positions = first.character_positions().unwrap();
    assert_eq!(positions.len(), 5);
    assert!(positions.windows(2).all(|pair| pair[1] > pair[0]));
    let (a, b) = (first.bounds().unwrap(), second.bounds().unwrap());
    assert!((a.x0 - 8.0).abs() < 0.01 && (b.y0 - a.y0 - 20.0).abs() < 0.01);
    let selection = field.text_selection().unwrap();
    assert_eq!(selection.focus.node, runs[1].0);
    assert_eq!(selection.focus.character_index, 1);
    assert!(!field.supports_action(Action::SetValue), "a partial view");
}

#[test]
fn scrolling_a_wheel_pane_is_one_page_at_its_centre() {
    let (rt, tree, update) = setup();
    let request = |action| ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: id_by_key(&update, "field"),
        data: None,
    };
    let (key, at, delta) = wheel_step(&rt, &tree, &request(Action::ScrollDown)).unwrap();
    assert_eq!((key.as_str(), at), ("field", (100.0, 50.0)));
    assert!((delta + 87.5).abs() < 0.01);
    let up = wheel_step(&rt, &tree, &request(Action::ScrollUp)).unwrap();
    assert!(up.2 > 0.0);
    assert!(wheel_step(&rt, &tree, &request(Action::Click)).is_none());
}
