//! Large-file editing: keystroke cost, line indexing and the virtualized viewer contract.

use std::time::Instant;

use lumen_input::KeyInput;

use super::support::*;

fn big_text(lines: usize) -> String {
    let mut text = String::new();
    for n in 0..lines {
        text.push_str(&format!("line {n:06} {}", "x".repeat(n % 71)));
        text.push('\n');
    }
    text
}

#[test]
fn typing_cost_on_a_two_megabyte_buffer() {
    let text = big_text(30_000);
    eprintln!("buffer bytes: {}", text.len());
    let (mut state, _dir) = editing_state("large-key-cost", &text);
    state.edit_buffer_for_test(|field| field.move_to(0, false));
    let mut measured = Vec::new();
    for (label, at) in [("start", 0), ("end", text.len())] {
        state.edit_buffer_for_test(|field| field.move_to(at, false));
        let started = Instant::now();
        let rounds = 20;
        for _ in 0..rounds {
            state.handle_key(KeyInput::Text("z".into()));
        }
        let each = started.elapsed() / rounds;
        eprintln!("handle_key at {label}: {each:?} per keystroke");
        assert!(
            each.as_millis() < 100,
            "handle_key at {label} took {each:?}"
        );
        measured.push(each);
        state.handle_key(KeyInput::Undo);
    }
    assert!(
        measured[1] <= measured[0] * 4,
        "typing at the end must not be quadratic: start {:?}, end {:?}",
        measured[0],
        measured[1]
    );
}
