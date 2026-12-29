//! Interactive cost budgets: streaming frame, context usage, tick, save, a long streaming reply,
//! a keystroke in a heavy chat and a very large code block. Frames go through `Runtime::frame`,
//! the path the window draws through.
//!
//! Ignored by default because they are timing tests: run them with a release build,
//! `cargo test --release -p lumen perf_budget -- --ignored --test-threads=1 --nocapture`.
//! `LUMEN_PERF_MAX_<NAME>` overrides a limit; the limits are several times the usual cost so a
//! shared runner stays green while a return of whole-transcript or whole-tree work does not.

use std::time::{Duration, Instant};

use super::*;
use crate::state::State;
use crate::view::chat::layout::ScrollSource;
use crate::view::tests::transcript::{stress_messages, stress_state};

fn ms(elapsed: Duration) -> f64 {
    elapsed.as_secs_f64() * 1000.0
}

/// Median, 95th percentile and maximum of the samples, printed under `name`.
fn report(name: &str, mut samples: Vec<f64>) -> (f64, f64, f64) {
    samples.sort_by(f64::total_cmp);
    let at = |i: usize| samples.get(i).copied().unwrap_or(0.0);
    let last = samples.len().saturating_sub(1);
    let out = (
        at(samples.len() / 2),
        at(samples.len() * 95 / 100),
        at(last),
    );
    println!(
        "PERF {name} n={} med={:.3}ms p95={:.3}ms max={:.3}ms",
        samples.len(),
        out.0,
        out.1,
        out.2
    );
    out
}

fn check(name: &str, value: f64, default: f64) {
    let limit = lumen_common::proc::login_env::var(format!("LUMEN_PERF_MAX_{name}"))
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(default);
    assert!(value <= limit, "{name}: {value:.3} ms over {limit} ms");
}

fn grow_last(state: &mut State, word: &str) {
    if let Some(msg) = state
        .raw()
        .sessions
        .first_mut()
        .and_then(|session| session.messages.last_mut())
    {
        msg.text.push_str(word);
    }
}

#[test]
#[ignore = "timing budget: release builds only"]
fn streaming_frame_and_context_usage() {
    lumen_framework::install_renderer_measure();
    for count in [600usize, 5000] {
        cache_reset();
        let (_dir, mut state) = stress_state("perf-frame", count);
        std::hint::black_box(state.context_usage());
        let miss = (0..30)
            .map(|_| {
                grow_last(&mut state, " w");
                let start = Instant::now();
                std::hint::black_box(state.context_usage());
                ms(start.elapsed())
            })
            .collect();
        let miss = report(&format!("context_miss n={count}"), miss);
        let mut runtime = Runtime::new(state, view, (1512.0, 948.0), Env::default());
        runtime.frame(0.0);
        let warm = (0..60)
            .map(|_| {
                let _ = runtime.state_mut();
                let start = Instant::now();
                runtime.frame(0.016);
                ms(start.elapsed())
            })
            .collect();
        report(&format!("warm_frame n={count}"), warm);
        let state = runtime.state();
        if let Some(session) = state.sessions().first() {
            let resolve = (0..60)
                .map(|_| {
                    let start = Instant::now();
                    let resolved = TranscriptLayout::resolve(
                        state,
                        session,
                        0,
                        760.0,
                        756.0,
                        ScrollSource::Fixed(0.0),
                    );
                    std::hint::black_box(resolved.layout.total());
                    ms(start.elapsed())
                })
                .collect();
            report(&format!("layout_resolve n={count}"), resolve);
        }
        let streaming = (0..60)
            .map(|_| {
                grow_last(runtime.state_mut(), " more streamed words");
                let start = Instant::now();
                runtime.frame(0.016);
                ms(start.elapsed())
            })
            .collect();
        let streaming = report(&format!("streaming_frame n={count}"), streaming);
        if count == 5000 {
            check("CONTEXT_MISS_MS", miss.0, 3.0);
            check("STREAMING_FRAME_MS", streaming.0, 15.0);
        }
    }
}

#[test]
#[ignore = "timing budget: release builds only"]
fn deferred_save_on_the_calling_thread() {
    for (sessions, messages) in [(20usize, 200usize), (2000, 40)] {
        let (_dir, mut state) = stress_state("perf-save", messages);
        let proto = state.sessions().first().cloned();
        if let Some(proto) = proto {
            for i in 1..sessions {
                let mut session = proto.clone();
                session.id = format!("perf-{i}");
                state.raw().sessions.push(session);
            }
        }
        state.toggle_sidebar();
        state.defer_saves();
        let changed = (0..15)
            .map(|_| {
                grow_last(&mut state, " async");
                ms(state.time_deferred_save())
            })
            .collect();
        let changed = report(&format!("save_changed {sessions}x{messages}"), changed);
        let draft = (0..15)
            .map(|_| {
                state.type_draft("x");
                ms(state.time_deferred_save())
            })
            .collect();
        let draft = report(&format!("save_draft {sessions}x{messages}"), draft);
        check("SAVE_MS", changed.0, 60.0);
        // On a small store the draft write is the only thing that could make this slow.
        let limit = if sessions == 20 { 5.0 } else { 60.0 };
        check("SAVE_DRAFT_MS", draft.0, limit);
    }
}

#[test]
#[ignore = "timing budget: release builds only"]
fn ticks_on_a_large_workspace() {
    let dir = temp_dir("perf-tick");
    let repo = temp_dir("perf-tick-repo");
    for folder in 0..1500 {
        let path = repo.join(format!("d{folder}"));
        assert!(std::fs::create_dir_all(&path).is_ok());
        for file in 0..20 {
            assert!(std::fs::write(path.join(format!("f{file}.rs")), "x\n").is_ok());
        }
    }
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_workspace(&repo);
    state.reload_files();
    let start = Instant::now();
    let mut ticks = Vec::new();
    while start.elapsed() < Duration::from_secs(12) {
        let tick = Instant::now();
        state.tick();
        ticks.push(ms(tick.elapsed()));
        std::thread::sleep(Duration::from_millis(50));
    }
    let ticks = report("tick_large_workspace", ticks);
    finish_background_work(&mut state);
    check("TICK_P95_MS", ticks.1, 8.0);
}

/// A reply of about `bytes`: headings, prose, lists and short fenced blocks, as an agent writes.
fn long_reply(bytes: usize) -> String {
    let mut text = String::new();
    let mut n = 0;
    while text.len() < bytes {
        text.push_str(&format!(
            "Paragraph {n} explains the change with `code` and **bold** words that wrap over more \
             than one line at the width of the chat lane.\n\n```rust\nfn step_{n}(x: u32) -> u32 \
             {{ x + {n} }}\n```\n\n- point one\n- point two\n\n"
        ));
        n += 1;
    }
    text
}

/// Frame times of `count` frames, `before` run ahead of each.
fn frames(
    runtime: &mut Runtime<State>,
    count: usize,
    mut before: impl FnMut(&mut State),
) -> Vec<f64> {
    (0..count)
        .map(|_| {
            before(runtime.state_mut());
            let start = Instant::now();
            runtime.frame(0.016);
            ms(start.elapsed())
        })
        .collect()
}

fn warm_runtime(state: State) -> Runtime<State> {
    let mut runtime = Runtime::new(state, view, (1512.0, 948.0), Env::default());
    runtime.frame(0.0);
    runtime.frame(0.016);
    runtime
}

#[test]
#[ignore = "timing budget: release builds only"]
fn long_reply_streaming_and_keystrokes() {
    lumen_framework::install_renderer_measure();
    for bytes in [20_000usize, 80_000] {
        cache_reset();
        let (_dir, mut state) = stress_state("perf-long", 6);
        if let Some(session) = state.raw().sessions.first_mut() {
            session.messages.push(Msg::assistant(long_reply(bytes)));
        }
        let last = state.sessions()[0].messages.len() - 1;
        state.simulate_turn(Some((0, last)));
        let mut runtime = warm_runtime(state);
        let streamed = frames(&mut runtime, 60, |state| {
            grow_last(state, " streamed words")
        });
        let streamed = report(&format!("long_reply_stream_frame {bytes}B"), streamed);
        let keys = frames(&mut runtime, 60, |state| state.type_draft("x"));
        let keys = report(&format!("long_reply_key_frame {bytes}B"), keys);
        if bytes == 80_000 {
            check("LONG_STREAM_FRAME_MS", streamed.0, 12.0);
            check("LONG_KEY_FRAME_MS", keys.0, 8.0);
        }
    }
}

#[test]
#[ignore = "timing budget: release builds only"]
fn keystrokes_in_a_heavy_chat() {
    lumen_framework::install_renderer_measure();
    for count in [200usize, 2000] {
        cache_reset();
        let (_dir, mut state) = stress_state("perf-heavy", 1);
        // Every reply ran four tools that each answered with 4 KB.
        let mut messages = stress_messages(count);
        for msg in &mut messages {
            if msg.role == RoleKind::Assistant {
                msg.tools = (0..4)
                    .map(|tool| {
                        let mut call = note("read", "crates/ui/src/lib.rs", "completed");
                        call.result =
                            format!("{tool} let value = state.apply(event);\n").repeat(100);
                        call
                    })
                    .collect();
            }
        }
        if let Some(session) = state.raw().sessions.first_mut() {
            session.messages = messages;
        }
        std::hint::black_box(state.context_usage());
        let mut runtime = warm_runtime(state);
        let keys = frames(&mut runtime, 60, |state| state.type_draft("x"));
        let keys = report(&format!("heavy_chat_key_frame n={count}"), keys);
        if count == 2000 {
            check("HEAVY_KEY_FRAME_MS", keys.0, 10.0);
        }
    }
}

#[test]
#[ignore = "timing budget: release builds only"]
fn frames_of_a_very_large_code_block() {
    lumen_framework::install_renderer_measure();
    for bytes in [80_000usize, 400_000] {
        cache_reset();
        let (_dir, mut state) = stress_state("perf-code", 2);
        let mut source = String::from("```rust\n");
        let mut n = 0;
        while source.len() < bytes {
            source.push_str(&format!(
                "    let value_{n} = compute({n}, \"name\")?; // step {n}\n"
            ));
            n += 1;
        }
        if let Some(session) = state.raw().sessions.first_mut() {
            session.messages.push(Msg::assistant(source));
        }
        let last = state.sessions()[0].messages.len() - 1;
        let mut runtime = warm_runtime(state);
        let warm = frames(&mut runtime, 60, |_| {});
        let warm = report(&format!("code_block_frame {bytes}B"), warm);
        runtime.state_mut().simulate_turn(Some((0, last)));
        let streamed = frames(&mut runtime, 30, |state| {
            grow_last(state, "    more_streamed_code();\n");
        });
        let streamed = report(&format!("code_block_stream_frame {bytes}B"), streamed);
        if bytes == 400_000 {
            check("CODE_BLOCK_FRAME_MS", warm.0, 8.0);
            check("CODE_BLOCK_STREAM_FRAME_MS", streamed.0, 14.0);
        }
    }
}
