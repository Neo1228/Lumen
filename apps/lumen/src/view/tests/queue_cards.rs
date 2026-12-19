//! Queued-prompt cards above the composer: rows, per-row actions and overflow.

use super::*;
use lumen_framework::KeyInput;

const SIZE: (f32, f32) = (1512.0, 948.0);

fn queued_state(tag: &str, prompts: &[&str]) -> State {
    let dir = temp_dir(tag);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.simulate_turn(None);
    for prompt in prompts {
        state.handle_key(KeyInput::Text((*prompt).into()));
        state.submit_from_composer();
    }
    state
}

/// Hover the element keyed `key`: the window loop forwards the runtime's hover key to the state,
/// so the helper does the same and renders again.
fn hover(runtime: &mut Runtime<State>, key: &str) {
    runtime.state_mut().set_hover(Some(key.to_owned()));
    runtime.frame(0.0);
}

#[test]
fn queue_tray_lists_each_prompt_with_a_steer_button_and_hover_tools() {
    let state = queued_state("queue-cards-view", &["one", "two"]);
    let mut runtime = runtime_for(state, SIZE);
    let text = runtime.tree_text().to_owned();
    for key in [
        "key=chat.queue ",
        "key=queue.fold",
        "key=queue.row.0",
        "key=queue.row.1",
        "key=queue.send.0",
        "key=queue.send.1",
    ] {
        assert!(text.contains(key), "missing {key}:\n{text}");
    }
    assert!(text.contains("Steer"), "{text}");
    assert!(
        !text.contains("key=queue.remove.0"),
        "tools stay hidden until hover:\n{text}"
    );
    hover(&mut runtime, "queue.row.1");
    let text = runtime.tree_text().to_owned();
    for key in [
        "key=queue.edit.1",
        "key=queue.up.1",
        "key=queue.down.1",
        "key=queue.remove.1",
    ] {
        assert!(text.contains(key), "missing {key}:\n{text}");
    }
    assert!(!text.contains("key=queue.remove.0"), "{text}");
}

#[test]
fn a_single_prompt_has_no_reorder_buttons() {
    let state = queued_state("queue-cards-single", &["only"]);
    let mut runtime = runtime_for(state, SIZE);
    hover(&mut runtime, "queue.row.0");
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=queue.remove.0"), "{text}");
    assert!(!text.contains("key=queue.up.0"), "{text}");
}

#[test]
fn tool_buttons_remove_reorder_and_edit() {
    let state = queued_state("queue-cards-press", &["one", "two", "three"]);
    let mut runtime = runtime_for(state, SIZE);
    hover(&mut runtime, "queue.row.0");
    click(&mut runtime, "queue.down.0");
    let order: Vec<String> = runtime
        .state()
        .chat_queue_cards()
        .into_iter()
        .map(|card| card.preview)
        .collect();
    assert_eq!(order, ["two", "one", "three"]);
    hover(&mut runtime, "queue.row.1");
    click(&mut runtime, "queue.remove.1");
    assert_eq!(runtime.state().chat_queued_count(), 2);
    hover(&mut runtime, "queue.row.0");
    click(&mut runtime, "queue.edit.0");
    assert_eq!(runtime.state().composer().draft, "two");
    assert_eq!(runtime.state().chat_queued_count(), 1);
}

#[test]
fn long_queues_fold_and_expand() {
    let prompts = ["a", "b", "c", "d", "e", "f"];
    let state = queued_state("queue-cards-overflow", &prompts);
    let mut runtime = runtime_for(state, SIZE);
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=queue.row.2"), "{text}");
    assert!(!text.contains("key=queue.row.3"), "{text}");
    assert!(text.contains("+3 more"), "{text}");
    click(&mut runtime, "queue.more");
    assert!(runtime.tree_text().contains("key=queue.row.5"));
    click(&mut runtime, "queue.fold");
    let text = runtime.tree_text().to_owned();
    assert!(!text.contains("key=queue.row.0"), "{text}");
    assert!(text.contains("6 queued"), "{text}");
}
