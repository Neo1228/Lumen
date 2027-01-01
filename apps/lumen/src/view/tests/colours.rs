//! Syntax colours are asked for only for what is drawn, are kept while it is, and arrive from
//! the workers.

use super::*;
use crate::view::chat::code::{arrived, begin_frame, block, file, seen};
use std::sync::Arc;
use std::time::Duration;

const WINDOW: (f32, f32) = (1280.0, 900.0);

fn rust_block(n: usize) -> String {
    format!("```rust\nfn block_{n}() {{\n    let value = {n};\n    value\n}}\n```")
}

/// A statement of about `kib` KiB that makes a node every other byte.
fn dense(n: usize, kib: usize) -> String {
    format!("let v_{n} = a{};", "+a".repeat(kib * 512))
}

fn settle() {
    lumen_core::jobs::wait_idle(Duration::from_secs(60)).unwrap();
}

/// Parses started by one more rebuild of the view.
fn rebuild(runtime: &mut Runtime<State>) -> usize {
    let before = seen().parses;
    runtime.state_mut();
    runtime.frame(0.0);
    seen().parses - before
}

fn chat(name: &str, replies: Vec<String>) -> (TempDir, Runtime<State>) {
    cache_reset();
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.raw().sessions[0].messages = replies.into_iter().map(Msg::assistant).collect();
    state.handle_resize(WINDOW.0, WINDOW.1);
    let runtime = runtime_for(state, WINDOW);
    (dir, runtime)
}

#[test]
fn a_message_with_many_code_blocks_parses_only_those_drawn() {
    let reply = (0..25).map(rust_block).collect::<Vec<_>>().join("\n\n");
    let (_dir, mut runtime) = chat("colours-25", vec![reply]);
    let first = seen().parses;
    assert!((1..12).contains(&first), "{first} of 25 blocks were parsed");
    assert_eq!(rebuild(&mut runtime), 0, "nothing changed");
    assert_eq!(rebuild(&mut runtime), 0, "nothing changed");
}

#[test]
fn opening_and_resizing_a_long_chat_parses_only_what_is_drawn() {
    let replies = (0..48).map(rust_block).collect();
    let (_dir, mut runtime) = chat("colours-48", replies);
    let first = seen().parses;
    assert!(
        (1..12).contains(&first),
        "{first} of 48 messages were parsed"
    );
    for width in [1100.0, 900.0, 1000.0] {
        runtime.state_mut().handle_resize(width, WINDOW.1);
        runtime.resize(width, WINDOW.1);
        runtime.frame(0.0);
    }
    assert!(
        seen().parses <= first + 3,
        "{} after {first}",
        seen().parses
    );
    assert_eq!(rebuild(&mut runtime), 0);
}

#[test]
fn a_pull_request_page_with_many_files_colours_the_ones_in_view() {
    cache_reset();
    let dir = temp_dir("colours-pr");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.handle_resize(WINDOW.0, WINDOW.1);
    state.seed_expanded_pr_files(30);
    let mut runtime = runtime_for(state, WINDOW);
    runtime.frame(0.0);
    let first = seen().parses;
    assert!((1..15).contains(&first), "{first} of 30 files were parsed");
    assert_eq!(rebuild(&mut runtime), 0, "nothing changed");
    let mut total = first;
    for step in 1..=40 {
        runtime.state_mut().set_forge_pr_scroll(200.0 * step as f32);
        runtime.frame(0.0);
        let step = rebuild(&mut runtime);
        assert_eq!(step, 0, "the rebuild after a scroll step");
        total = seen().parses;
    }
    assert!(
        total > first + 15,
        "the page did scroll to other files: {first} {total}"
    );
    assert!(total <= 30, "{total} parses for 30 files");
}

#[test]
fn what_one_frame_draws_is_kept_however_much_it_is() {
    let sources: Vec<String> = (0..30).map(|n| format!("fn kept_{n}() {{}}")).collect();
    for _ in 0..3 {
        begin_frame();
        for source in &sources {
            assert!(block("rust", source, false).is_some());
        }
    }
    assert_eq!(seen().parses, 30);
    // Two frames without them, then something new: the old ones make room.
    begin_frame();
    begin_frame();
    begin_frame();
    assert!(seen().entries <= 24, "{}", seen().entries);
}

#[test]
fn a_block_that_starts_like_another_does_not_take_its_colours_over() {
    let (short, long) = ("let a = 1;", "let a = 1;\nlet b = 2;");
    for _ in 0..3 {
        begin_frame();
        block("rust", short, false);
        block("rust", long, false);
    }
    assert_eq!(seen().parses, 2);
}

#[test]
fn one_frame_does_no_more_than_its_budget_here() {
    let sources: Vec<String> = (0..6).map(|n| dense(n, 20)).collect();
    begin_frame();
    for source in &sources {
        block("rust", source, false);
    }
    let first = seen();
    assert!(
        first.spent <= 100 * 1024,
        "{} units on this thread",
        first.spent
    );
    assert!(first.running <= 2, "{} workers", first.running);
    for _ in 0..20 {
        settle();
        begin_frame();
        for source in &sources {
            block("rust", source, false);
        }
        assert!(seen().spent <= 100 * 1024 && seen().running <= 2);
    }
    assert!(
        sources.iter().all(|s| block("rust", s, false).is_some()),
        "all coloured in the end"
    );
}

#[test]
fn hostile_blocks_stay_within_the_frame_budget_here() {
    let hostile = [
        dense(0, 32),
        format!("let x = {}1{};", "(".repeat(10_000), ")".repeat(10_000)),
        format!("let x = {}", "[".repeat(10_000)),
        dense(1, 200),
    ];
    for source in &hostile {
        begin_frame();
        block("rust", source, false);
        assert!(
            seen().spent <= 100 * 1024,
            "{} units for {} bytes",
            seen().spent,
            source.len()
        );
        settle();
    }
}

#[test]
fn a_finished_worker_marks_the_view_dirty_once_through_tick() {
    let dir = temp_dir("colours-tick");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let source = dense(0, 100);
    arrived();
    begin_frame();
    assert!(
        block("rust", &source, false).is_none(),
        "too much for this thread"
    );
    assert_eq!(seen().running, 1);
    settle();
    // The state's own tick may ask for a redraw too; drain it first.
    state.tick();
    assert!(crate::view::tick(&mut state), "the colours arrived");
    assert!(!arrived(), "reported once");
    begin_frame();
    assert!(block("rust", &source, false).is_some());
    assert_eq!(seen().parses, 1);
}

#[test]
fn a_result_is_not_thrown_away_before_it_is_read() {
    let text = format!("fn f() {{}}\n{}", dense(0, 100));
    let lines = Arc::new(lumen_core::textlines::TextLines::from_text(text, 10));
    begin_frame();
    assert!(file("rs", &lines).is_none());
    // Frames that ask for many other things and not for the file.
    for frame in 0..4 {
        begin_frame();
        for n in 0..30 {
            block("rust", &format!("fn other_{frame}_{n}() {{}}"), false);
        }
    }
    settle();
    let parses = seen().parses;
    begin_frame();
    assert!(file("rs", &lines).is_some(), "the worker's colours");
    assert_eq!(seen().parses, parses, "not parsed again");
}

#[test]
fn a_worker_that_dies_leaves_the_tokenizer_and_is_not_started_again() {
    let source = dense(0, 100);
    crate::view::chat::code::doom_next_worker();
    begin_frame();
    assert!(block("rust", &source, false).is_none());
    // The panic is the worker's; waiting for it is not an error here.
    let _ = lumen_core::jobs::wait_idle(Duration::from_secs(60));
    for _ in 0..3 {
        begin_frame();
        assert!(block("rust", &source, false).is_none());
    }
    assert_eq!((seen().parses, seen().running), (1, 0));
}
