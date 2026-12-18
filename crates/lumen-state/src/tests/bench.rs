//! Interaction latency benches (`cargo test --release -p lumen-state bench_ -- --ignored
//! --nocapture`). Each prints its numbers; budgets are loose so a loaded machine does not flake
//! them, but a quadratic regression fails.

use std::time::{Duration, Instant};

use lumen_input::{ChordKey, KeyInput};

use super::support::*;
use crate::status::StatusMessage;
use crate::*;

fn per_op(total: Duration, n: usize) -> Duration {
    total / n.max(1) as u32
}

fn percentile(timings: &mut [Duration], pct: usize) -> Duration {
    timings.sort();
    timings[(timings.len() * pct / 100).min(timings.len() - 1)]
}

/// Typing in a ~5k-line editor buffer: one key = text-field edit + view sync + caret reveal.
#[test]
#[ignore]
fn bench_typing_in_a_5k_line_editor() {
    let source: String = (0..5000)
        .map(|n| format!("    let value_{n} = compute({n}, \"text\"); // line {n}\n"))
        .collect();
    let (mut state, _dir) = editing_state("bench-editor", &source);
    // Put the caret in the middle of the file.
    for _ in 0..2500 {
        state.handle_chord(lumen_input::Chord {
            key: ChordKey::Down,
            mods: Default::default(),
        });
    }
    let mut timings = Vec::new();
    let (mut keys, mut marks, mut content) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..300 {
        let t = Instant::now();
        state.handle_key(KeyInput::Text("x".into()));
        let key = t.elapsed();
        // What the view asks for on the rebuild this key triggers.
        let t = Instant::now();
        let _ = state.editor_marks();
        let mark = t.elapsed();
        let t = Instant::now();
        let _ = state.viewer_content();
        let text = t.elapsed();
        timings.push(key + mark + text);
        keys.push(key);
        marks.push(mark);
        content.push(text);
    }
    let p50 = percentile(&mut timings, 50);
    let p99 = percentile(&mut timings, 99);
    println!(
        "editor 5k lines ({} KB): total p50={p50:?} p99={p99:?}; key p50={:?}, marks p50={:?}, content p50={:?}",
        source.len() / 1024,
        percentile(&mut keys, 50),
        percentile(&mut marks, 50),
        percentile(&mut content, 50),
    );
    assert!(p50 < Duration::from_millis(40), "typing p50 {p50:?}");
}

/// Typing in a 200-line composer draft: key handling plus the geometry the view computes for the
/// row height and the paint on every rebuild.
#[test]
#[ignore]
fn bench_typing_in_a_200_line_composer() {
    let (mut state, _dir) = fresh_state("bench-composer");
    let draft: String = (0..200)
        .map(|n| format!("line {n}: the quick brown fox jumps over the lazy dog again and again\n"))
        .collect();
    state.handle_key(KeyInput::Text(draft));
    let mut timings = Vec::new();
    let mut frame = Vec::new();
    for _ in 0..200 {
        let t = Instant::now();
        state.handle_key(KeyInput::Text("x".into()));
        timings.push(t.elapsed());
        let t = Instant::now();
        let _ = state.composer_geometry(760.0, 900.0).row_h();
        let paint = state.composer_paint(760.0, 900.0);
        std::hint::black_box(&paint);
        frame.push(t.elapsed());
    }
    println!(
        "composer 200 lines: key p50={:?} p99={:?}; frame geometry+paint p50={:?} p99={:?}",
        percentile(&mut timings.clone(), 50),
        percentile(&mut timings, 99),
        percentile(&mut frame.clone(), 50),
        percentile(&mut frame, 99),
    );
    let p50 = percentile(&mut frame, 50);
    assert!(p50 < Duration::from_millis(8), "composer frame p50 {p50:?}");
}

/// Drag-selecting across a 1000-message transcript: state sees the ~60 visible lines per frame.
#[test]
#[ignore]
fn bench_selection_drag_over_a_1000_message_transcript() {
    let (mut state, _dir) = big_state("bench-select", 1, 1000, 300);
    let lines: Vec<SelectableLine> = (0..60)
        .map(|row| {
            let len = 40;
            SelectableLine {
                msg: 500 + row / 3,
                start: (row % 3) * len,
                len,
                top: row as f32 * 20.0,
                bottom: row as f32 * 20.0 + 20.0,
                edges: (0..=len).map(|i| 100.0 + i as f32 * 7.0).collect(),
            }
        })
        .collect();
    state.report_selectable_lines(lines.clone());
    assert!(state.selection_pointer_down_ext(120.0, 10.0, false, 1));
    let mut moves = Vec::new();
    let mut paint = Vec::new();
    for step in 0..600 {
        let y = 10.0 + (step % 1100) as f32;
        let t = Instant::now();
        state.selection_pointer_move(300.0, y);
        moves.push(t.elapsed());
        // Painting: the view asks for the selected columns of every line on each rebuild.
        let t = Instant::now();
        state.report_selectable_lines(lines.clone());
        for line in &lines {
            std::hint::black_box(state.selection_columns(line.msg, line.start, line.len));
        }
        paint.push(t.elapsed());
    }
    state.selection_pointer_up();
    let t = Instant::now();
    state.chat_select_all();
    let all = t.elapsed();
    let t = Instant::now();
    let copied = state.chat_selection_text().map_or(0, |text| text.len());
    let copy = t.elapsed();
    println!(
        "selection: move p50={:?} p99={:?}; report+paint 60 lines p50={:?}; select_all={all:?}; copy 1000 msgs ({} KB)={copy:?}",
        percentile(&mut moves.clone(), 50),
        percentile(&mut moves, 99),
        percentile(&mut paint.clone(), 50),
        copied / 1024
    );
    assert!(percentile(&mut paint, 50) < Duration::from_millis(2));
    assert!(copy < Duration::from_millis(500), "copy {copy:?}");
}

/// A typing burst with the desktop debounce: one write, and the per-key cost of asking for it.
#[test]
#[ignore]
fn bench_save_debounce_during_a_typing_burst() {
    let (mut state, _dir) = fresh_state("bench-debounce");
    state.store.save_debounce = Duration::from_millis(100);
    let writes0 = state.store.save_stats.main_bytes.get() + state.store.save_stats.log_bytes.get();
    let mut timings = Vec::new();
    let (mut key_max, mut request_max, mut flush_max) =
        (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    let started = Instant::now();
    for _ in 0..500 {
        let t = Instant::now();
        state.handle_key(KeyInput::Text("a".into()));
        let key = t.elapsed();
        let t = Instant::now();
        state.save();
        let request = t.elapsed();
        let t = Instant::now();
        state.flush_due_save();
        let flush = t.elapsed();
        key_max = key_max.max(key);
        request_max = request_max.max(request);
        flush_max = flush_max.max(flush);
        timings.push(key + request + flush);
    }
    let burst = started.elapsed();
    let slowest = timings.iter().max().copied().unwrap_or_default();
    let requests = state.store.save_stats.requests.get();
    assert!(
        state.save_pending(),
        "a burst shorter than the debounce window writes nothing yet"
    );
    state.flush_saves();
    assert!(!state.save_pending());
    let writes =
        state.store.save_stats.main_bytes.get() + state.store.save_stats.log_bytes.get() - writes0;
    println!(
        "debounce: 500 keys in {burst:?} ({:?}/key, p99 {:?}, slowest {slowest:?}; max key {key_max:?} request {request_max:?} flush {flush_max:?}), {requests} save requests, {writes} bytes written",
        per_op(burst, 500),
        percentile(&mut timings, 99),
    );
}

/// Cost of one `save_now` (what a debounce flush spends on the UI thread), first and steady state.
#[test]
#[ignore]
fn bench_save_now_latency() {
    let (mut state, _dir) = fresh_state("bench-save-now");
    let mut times = Vec::new();
    for round in 0..12 {
        state.status = StatusMessage::info(format!("round {round}"));
        state.draft = "x".repeat(round);
        state.sidebar_width += 1.0;
        let t = Instant::now();
        state.save_now();
        times.push(t.elapsed());
    }
    println!(
        "save_now: first={:?} rest p50={:?} max={:?}",
        times[0],
        percentile(&mut times[1..].to_vec(), 50),
        times[1..].iter().max().unwrap()
    );
}

/// Cost of an idle `tick` with a 30-session, 1,500-message-per-session transcript (the unit test
/// `idle_tick_does_no_transcript_work_with_a_large_transcript` pins the behaviour; this is the timing).
#[test]
#[ignore]
fn bench_idle_tick() {
    let (mut state, _dir) = big_state("bench-idle-tick", 30, 200, 1500);
    state.save();
    let ticks = 500usize;
    let started = Instant::now();
    for _ in 0..ticks {
        state.tick();
    }
    let per_tick = per_op(started.elapsed(), ticks);
    println!("idle_tick={per_tick:?}");
    assert!(
        per_tick < Duration::from_millis(2),
        "idle tick too slow: {per_tick:?}"
    );
}
