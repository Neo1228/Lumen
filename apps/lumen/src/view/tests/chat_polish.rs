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

fn scene_tree(name: &str, scene: &str) -> String {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.join("data"));
    assert!(state.apply_scene(scene), "unknown scene {scene}");
    tree(state, 1512.0, 982.0)
}

#[test]
fn the_agent_action_row_carries_scroll_to_top_and_the_message_time() {
    let text = scene_tree("action-row-time", "chat-md");
    assert!(
        text.contains(".top role=button label=\"Scroll this message to top\""),
        "{text}"
    );
    // The scene pins its clock to 15:42 UTC and stamps the reply ten minutes earlier.
    assert!(text.contains("Text \"3:32 PM\""), "{text}");
}

#[test]
fn the_rollup_lists_the_turns_files_and_unfolds_a_real_diff() {
    let closed = scene_tree("rollup-closed", "chat-md");
    assert!(closed.contains("Text \"3 changed files\""), "{closed}");
    assert!(closed.contains("label=\"Review\"") && closed.contains("label=\"Restore files\""));
    assert!(closed.contains("label=\"Show diff: src/backoff.rs\" checked=false"));
    assert!(!closed.contains("CAP_MS"), "folded files draw no diff");
    let open = scene_tree("rollup-open", "chat-rollup");
    assert!(
        open.contains("label=\"Show diff: src/backoff.rs\" checked=true"),
        "{open}"
    );
    assert!(open.contains("Text \"Edited\""), "{open}");
    assert!(
        open.contains("CAP_MS"),
        "the snapshot diff text is drawn: {open}"
    );
}

#[test]
fn lists_and_chips_stay_on_the_pixel_grid() {
    // An inline code chip after prose of a fractional width gets a gap that lands it on a
    // whole pixel.
    let text = scene_tree("chip-grid", "chat-md");
    let chip = text
        .lines()
        .find(|line| line.contains("Text \"watchdog\""))
        .expect("the list item with a code chip");
    let x = chip
        .split('[')
        .nth(1)
        .and_then(|rest| rest.split(',').next());
    assert!(x.is_some_and(|x| x.parse::<f32>().is_ok()), "{chip}");
}
