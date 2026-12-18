//! The single pass `Runtime::commit` makes over a fresh view: structural access-tree keys,
//! motion tracks and text-input state.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use crate::el::{El, col, text};
use crate::geometry::{Color, Size, motion};
use crate::runtime::{Cx, Env, Runtime};

fn leaf(label: &str) -> El {
    text(label).size_px(40.0, 10.0)
}

fn nested_view(_: &(), _: &mut Cx<()>) -> El {
    col().size_px(200.0, 200.0).children(vec![
        leaf("zero"),
        El::accessible_tree(vec![
            leaf("one-zero"),
            El::accessible_tree(vec![leaf("one-one-zero")]),
            El::accessible_tree(vec![leaf("one-two-zero")]).key("explicit"),
        ]),
        col()
            .size_px(100.0, 20.0)
            .child(El::accessible_tree(vec![leaf("two-zero-zero")]).size_px(80.0, 10.0)),
    ])
}

fn hit_keys(runtime: &Runtime<()>) -> Vec<String> {
    runtime
        .scene()
        .hits
        .iter()
        .filter(|hit| hit.access_tree)
        .filter_map(|hit| hit.key.as_deref().map(str::to_owned))
        .collect()
}

#[test]
fn unkeyed_access_trees_get_their_child_path_as_key() {
    let runtime = Runtime::new((), nested_view, (200.0, 200.0), Env::default());
    let prefix = "\u{0}a11y\u{0}tree\u{0}";
    let mut keys = hit_keys(&runtime);
    keys.sort();
    let mut want = vec![
        format!("{prefix}.1"),
        format!("{prefix}.1.1"),
        "explicit".to_owned(),
        format!("{prefix}.2.0"),
    ];
    want.sort();
    assert_eq!(keys, want);
}

#[test]
fn a_root_access_tree_has_the_empty_path() {
    fn view(_: &(), _: &mut Cx<()>) -> El {
        El::accessible_tree(vec![leaf("only")]).size_px(100.0, 100.0)
    }
    let runtime = Runtime::new((), view, (100.0, 100.0), Env::default());
    assert_eq!(hit_keys(&runtime), ["\u{0}a11y\u{0}tree\u{0}".to_owned()]);
}

#[test]
fn access_tree_keys_are_stable_across_commits() {
    let mut runtime = Runtime::new((), nested_view, (200.0, 200.0), Env::default());
    let first = hit_keys(&runtime);
    for _ in 0..3 {
        runtime.mark_dirty();
        runtime.frame(0.016);
    }
    assert_eq!(hit_keys(&runtime), first);
}

struct Shown {
    input: bool,
    knob_x: f32,
}

fn shown_view(state: &Shown, _: &mut Cx<Shown>) -> El {
    let knob = El::row()
        .key("knob")
        .size(Size::Fixed(10.0), Size::Fixed(10.0))
        .fill(Color::rgb(9, 9, 9))
        .absolute(state.knob_x, 0.0)
        .motion(motion::SNAPPY);
    let mut root = col().size_px(200.0, 100.0).child(knob);
    if state.input {
        root = root.child(El::text_input(
            "name",
            "hello",
            13.0,
            Color::rgb(200, 200, 200),
        ));
    }
    root
}

#[test]
fn one_pass_keeps_motion_and_input_state_in_step_with_the_view() {
    let mut runtime = Runtime::new(
        Shown {
            input: true,
            knob_x: 0.0,
        },
        shown_view,
        (200.0, 100.0),
        Env::default(),
    );
    assert_eq!(runtime.text_value("name"), Some("hello"));
    assert!(!runtime.animating());
    runtime.state_mut().knob_x = 80.0;
    runtime.frame(0.016);
    assert!(
        runtime.animating(),
        "the knob's target moved: its track springs"
    );
    runtime.state_mut().input = false;
    runtime.frame(0.016);
    assert_eq!(
        runtime.text_value("name"),
        None,
        "a field the view dropped is gone"
    );
    assert!(runtime.presented("knob").is_some());
}
