//! Per-keystroke latency of the editor on a file near the 2 MiB editor limit. Ignored by default:
//! `cargo test --release -p lumen-state --lib editor_latency -- --ignored --nocapture`.

use std::fmt::Write as _;
use std::fs;
use std::time::Instant;

use lumen_input::KeyInput;

use super::support::*;
use crate::*;

fn big_source() -> String {
    let mut text = String::new();
    let mut n = 0;
    while text.len() < 1_900_000 {
        let _ = writeln!(
            text,
            "fn item_{n}(value: u32) -> u32 {{ value.wrapping_add({n}) }}"
        );
        n += 1;
    }
    text
}

fn open(vim: bool) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(if vim { "latency-vim" } else { "latency-plain" });
    fs::write(state.ws.cwd.join("big.rs"), big_source()).expect("write fixture");
    state.set_vim_mode(vim);
    state.open_file("big.rs");
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|v| v.path == "big.rs")
    });
    state.enter_edit_mode();
    assert!(state.code.editor.is_some(), "{}", state.status);
    (state, dir)
}

fn measure(label: &str, state: &mut State, mut key: impl FnMut(usize) -> KeyInput) {
    let mut samples = Vec::new();
    for index in 0..200 {
        let input = key(index);
        let started = Instant::now();
        state.handle_key(input);
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "LATENCY {label}: p50 {:.3} ms, p95 {:.3} ms, max {:.3} ms",
        samples[samples.len() / 2],
        samples[samples.len() * 95 / 100],
        samples[samples.len() - 1],
    );
}

#[test]
#[ignore = "timing run, not a check"]
fn editor_latency_on_a_large_file() {
    for vim in [false, true] {
        let mode = if vim { "vim" } else { "plain" };
        let (mut state, dir) = open(vim);
        // Put the caret in the middle of the file.
        let middle = state.code.editor.as_ref().map_or(0, |e| e.text.len() / 2);
        if let Some(editor) = state.code.editor.as_mut() {
            editor.cursor = middle;
        }
        if vim {
            state.handle_key(KeyInput::Text("i".into()));
        }
        measure(&format!("{mode} type"), &mut state, |_| {
            KeyInput::Text("x".into())
        });
        measure(&format!("{mode} backspace"), &mut state, |_| {
            KeyInput::Backspace
        });
        measure(&format!("{mode} newline"), &mut state, |_| KeyInput::Enter);
        if vim {
            state.handle_key(KeyInput::Escape);
        }
        measure(&format!("{mode} undo/redo"), &mut state, |i| {
            if i % 2 == 0 {
                KeyInput::Undo
            } else {
                KeyInput::Redo
            }
        });
        let _ = fs::remove_dir_all(&dir);
    }
}
