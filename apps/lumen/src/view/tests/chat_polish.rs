//! Chat surface polish: markdown links, the slash popover and the todo panel's lane.

use super::*;
use crate::view::chat::inline::explode_links;

fn laid_out(state: State, size: (f32, f32)) -> Runtime<State> {
    let mut runtime = Runtime::new(state, view, size, Env::default());
    runtime.frame(0.0);
    runtime
}

#[test]
fn a_link_label_wraps_into_complete_links() {
    assert_eq!(
        &*explode_links("see [the retry notes](https://docs.invalid/r) now"),
        "see [the](https://docs.invalid/r) [retry](https://docs.invalid/r) [notes](https://docs.invalid/r) now"
    );
    assert_eq!(&*explode_links("plain text"), "plain text");
    assert_eq!(&*explode_links("[one](a.rs)"), "[one](a.rs)");
    assert_eq!(&*explode_links("[a [b](c)"), "[a [b](c)");
}

#[test]
fn every_wrapped_line_of_a_link_keeps_its_target() {
    let text =
        "Read [the long retry policy notes for the stream client](https://docs.invalid/r) first.";
    let lines = wrap_inline_to_width(text, 13.0, 120.0, 140.0);
    assert!(lines.len() > 2, "{lines:?}");
    let mut labelled: Vec<String> = Vec::new();
    for line in &lines {
        for span in inline_spans(line) {
            match span.link.as_deref() {
                Some(target) => {
                    assert_eq!(target, "https://docs.invalid/r");
                    labelled.push(span.text.trim().to_owned());
                }
                None => assert!(!span.text.contains("]("), "raw link syntax on {line:?}"),
            }
        }
    }
    assert_eq!(
        labelled.join(" ").split_whitespace().collect::<Vec<_>>(),
        [
            "the", "long", "retry", "policy", "notes", "for", "the", "stream", "client"
        ]
    );
}

#[test]
fn a_link_is_painted_as_a_pressable_run_with_its_label_only() {
    let dir = temp_dir("link-scene");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let build = crate::state::SCENES
        .iter()
        .find(|(name, _)| *name == "chat-rich")
        .map(|(_, build)| *build)
        .expect("chat-rich scene");
    build(&mut state);
    let runtime = laid_out(state, (1568.0, 1005.0));
    let tree = runtime.tree_text();
    assert!(tree.contains("role=link"), "no link run in the tree");
    assert!(!tree.contains("](https"), "raw link syntax painted");
}

#[test]
fn slash_rows_are_pressable_and_accepting_one_fills_the_draft() {
    let dir = temp_dir("slash-click");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.handle_resize(1568.0, 1005.0);
    state.handle_key(lumen_framework::KeyInput::Text("/ne".into()));
    let mut runtime = laid_out(state, (1568.0, 1005.0));
    assert!(runtime.tree_text().contains("key=slash.row.0 "));
    runtime.state_mut().slash_popup_accept(0);
    assert_eq!(runtime.state().composer().draft, "/new ");
}
