//! Ignored benchmarks (`cargo test --release -p lumen -- --ignored --nocapture <name>`): the
//! transcript build (lazy vs full), the inspector viewer body and terminal rows.
use super::transcript::{stress_messages, stress_state};
use super::*;
use crate::view::chat::layout::{Resolved, ScrollSource};
use std::time::Instant;

const CHAT_W: f32 = 760.0;
const VIEW_H: f32 = 828.0 - 72.0;

/// `cargo test --release -p lumen transcript_build_bench -- --ignored --nocapture`
#[test]
#[ignore = "benchmark: run with --release --ignored --nocapture"]
fn transcript_build_bench() {
    for count in [200usize, 1000, usize::MAX] {
        if count == usize::MAX && std::env::var("LUMEN_BENCH_STORE").is_err() {
            continue;
        }
        cache_reset();
        let name = if count == usize::MAX {
            "store".to_owned()
        } else {
            count.to_string()
        };
        let (_dir, state) = stress_state("bench", count);
        let session = &state.sessions()[0];
        let time = |label: &str, reps: u32, mut run: Box<dyn FnMut() -> usize + '_>| {
            let mut nodes = 0;
            if reps > 1 {
                // Warm the measure cache (and the memo, for lazy paths) before timing.
                nodes = run();
            }
            let started = Instant::now();
            for _ in 0..reps {
                nodes = run();
            }
            let ms = started.elapsed().as_secs_f64() * 1000.0 / f64::from(reps);
            println!("{name:>6} msgs  {label:<34} {ms:>9.3} ms/frame  ({nodes} visible rows)");
        };
        time(
            "full build + slice (old path)",
            5,
            Box::new(|| {
                let items = build_items(&state, session, 0, CHAT_W);
                slice_items(items, CHAT_W, VIEW_H, 0.0).len()
            }),
        );
        cache_reset();
        time(
            "lazy: cold (memo empty)",
            1,
            Box::new(|| {
                let layout = TranscriptLayout::measure(&state, session, 0, CHAT_W);
                layout
                    .slice(&state, session, 0, CHAT_W, window(VIEW_H, 0.0))
                    .len()
            }),
        );
        time(
            "lazy: warm (hover/keystroke frame)",
            50,
            Box::new(|| {
                let layout = TranscriptLayout::measure(&state, session, 0, CHAT_W);
                layout
                    .slice(&state, session, 0, CHAT_W, window(VIEW_H, 0.0))
                    .len()
            }),
        );
        let stats = cache_stats();
        println!(
            "{name:>6} msgs  memo: {} hits / {} misses / {} entries",
            stats.hits, stats.misses, stats.entries
        );
        let mut width = CHAT_W;
        time(
            "lazy: every frame a new width",
            3,
            Box::new(|| {
                width -= 1.0;
                let layout = TranscriptLayout::measure(&state, session, 0, width);
                layout
                    .slice(&state, session, 0, width, window(VIEW_H, 0.0))
                    .len()
            }),
        );
        // The production path: exact heights near the viewport, estimates elsewhere.
        let resolved = |state: &State, width: f32| {
            let session = &state.sessions()[0];
            let Resolved { layout, scroll_up } = TranscriptLayout::resolve(
                state,
                session,
                0,
                width,
                VIEW_H,
                ScrollSource::Fixed(0.0),
            );
            layout
                .slice(state, session, 0, width, window(VIEW_H, scroll_up))
                .len()
        };
        cache_reset();
        time(
            "resolve: cold (memo empty)",
            1,
            Box::new(|| resolved(&state, CHAT_W)),
        );
        time("resolve: warm", 50, Box::new(|| resolved(&state, CHAT_W)));
        let mut width = CHAT_W;
        time(
            "resolve: every frame a new width",
            5,
            Box::new(|| {
                width -= 1.0;
                resolved(&state, width)
            }),
        );
        let (_rt_dir, rt_state) = stress_state("bench-rt", count);
        let mut runtime = Runtime::new(rt_state, view, (1568.0, 1005.0), Env::default());
        runtime.frame(0.0);
        let started = Instant::now();
        let reps = 20;
        for _ in 0..reps {
            runtime.mark_dirty();
            runtime.frame(0.0);
        }
        println!(
            "{name:>6} msgs  Runtime dirty frame (view+layout)    {:>9.3} ms/frame",
            started.elapsed().as_secs_f64() * 1000.0 / f64::from(reps)
        );
    }
}

/// What the estimate path costs on varied messages (`corpus`: code, tables, lists, CJK, tools),
/// per frame, against the one-line `bytes / width` model it replaced.
///
/// `cargo test --release -p lumen estimate_path_bench -- --ignored --nocapture`
#[test]
#[ignore = "benchmark: run with --release --ignored --nocapture"]
fn estimate_path_bench() {
    use super::transcript::corpus::{corpus, corpus_state};
    use crate::view::chat::layout::estimate_all;
    for count in [600usize, 2000] {
        let messages = corpus(count, 0x5eed_0001);
        let (_dir, state) = corpus_state("bench-estimate", &messages);
        let session = &state.sessions()[0];
        let per_frame = |label: &str, reps: u32, mut run: Box<dyn FnMut() -> usize + '_>| {
            let started = Instant::now();
            let mut last = 0;
            for _ in 0..reps {
                last = run();
            }
            let ms = started.elapsed().as_secs_f64() * 1000.0 / f64::from(reps);
            println!("{count:>5} msgs  {label:<44} {ms:>9.3} ms/frame  ({last})");
        };
        // The old model: a few multiplications per message, no text scan.
        let mut width = CHAT_W;
        per_frame(
            "legacy bytes/width formula, all messages",
            200,
            Box::new(|| {
                width -= 0.25;
                session
                    .messages
                    .iter()
                    .map(|msg| 64.0 + 175.0 * (msg.text.len() + msg.thought.len()) as f32 / width)
                    .sum::<f32>() as usize
            }),
        );
        let resolved = |width: f32, scroll_up: f32| {
            let Resolved { layout, scroll_up } = TranscriptLayout::resolve(
                &state,
                session,
                0,
                width,
                VIEW_H,
                ScrollSource::Fixed(scroll_up),
            );
            let built = count - layout.estimated();
            layout
                .slice(&state, session, 0, width, window(VIEW_H, scroll_up))
                .len()
                + built * 1000
        };
        // Text shaping caches are per process: the first transcript pays them, this one is warm.
        per_frame(
            "resolve: first ever (fonts and shaping cold)",
            1,
            Box::new(|| resolved(CHAT_W, 0.0)),
        );
        cache_reset();
        per_frame(
            "resolve: memo and shapes empty",
            1,
            Box::new(|| resolved(CHAT_W, 0.0)),
        );
        cache_reset();
        per_frame(
            "estimate: scan every message (shapes empty)",
            1,
            Box::new(|| estimate_all(&state, session, 0, CHAT_W).len()),
        );
        per_frame(
            "estimate: every message, warm shapes",
            50,
            Box::new(|| estimate_all(&state, session, 0, CHAT_W).len()),
        );
        let mut estimate_width = CHAT_W;
        per_frame(
            "estimate: every message, new width each frame",
            50,
            Box::new(|| {
                estimate_width -= 0.5;
                estimate_all(&state, session, 0, estimate_width).len()
            }),
        );
        per_frame("resolve: warm", 50, Box::new(|| resolved(CHAT_W, 0.0)));
        let mut width = CHAT_W;
        per_frame(
            "resolve: every frame a new width",
            20,
            Box::new(|| {
                width -= 1.0;
                resolved(width, 0.0)
            }),
        );
        let mut scroll = 0.0;
        per_frame(
            "resolve: scrolled mid-transcript, new width",
            20,
            Box::new(|| {
                width -= 1.0;
                scroll = 30_000.0;
                resolved(width, scroll)
            }),
        );
    }
}

pub(super) fn viewer_state(
    name: &str,
    path: &str,
    lines: Vec<String>,
    preview: bool,
) -> (TempDir, State) {
    let dir = temp_dir(name);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    // These helpers draw the viewer with the inspector's own functions.
    state.set_open_files_in_side_panel(true);
    // `ViewerState` is not exported: open a real file, then swap in the benchmark's lines.
    let name = path.rsplit('/').next().unwrap_or(path);
    let _ = std::fs::write(dir.join(name), "seed\n");
    *state.raw().cwd = dir.to_path_buf();
    state.open_file(name);
    for _ in 0..200 {
        if state.inspector().viewer.is_some() {
            break;
        }
        state.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        state.inspector().viewer.is_some(),
        "the benchmark file opened"
    );
    if let Some(viewer) = state.raw().viewer.as_mut() {
        viewer.path = path.into();
        viewer.is_binary = false;
        viewer.truncated = false;
        viewer.lines = lines;
    }
    *state.raw().viewer_preview = preview;
    (dir, state)
}

pub(super) fn markdown_doc_lines(sections: usize) -> Vec<String> {
    let mut out = Vec::new();
    for i in 0..sections {
        out.push(format!("## Section {i}"));
        out.push(String::new());
        out.push(format!("Paragraph {i} explains how the `renderer` keeps **text** shaped across frames and why the measure cache must survive a resize, with enough words to wrap over a couple of lines."));
        out.push(String::new());
        out.push(format!("- bullet one of {i}"));
        out.push("- bullet two with `inline code`".into());
        out.push(String::new());
        out.push("```rust".into());
        out.push(format!("fn section_{i}() -> usize {{ {i} }}"));
        out.push("```".into());
        out.push(String::new());
    }
    out
}

/// `cargo test --release -p lumen viewer_body_bench -- --ignored --nocapture`
#[test]
#[ignore = "benchmark: run with --release --ignored --nocapture"]
fn viewer_body_bench() {
    let cases: [(&str, &str, Vec<String>, bool); 2] = [
        ("markdown preview, 200 lines", "README.md", markdown_doc_lines(18), true),
        (
            "code viewer, 1200 lines",
            "src/lib.rs",
            (0..1200)
                .map(|i| {
                    // Typical source: mostly short lines, every fourth one wraps.
                    if i % 4 == 0 {
                        format!("    let value_{i} = compute(state, {i}); // a trailing comment that keeps the line long enough to wrap in a narrow inspector")
                    } else {
                        format!("    let value_{i} = compute({i});")
                    }
                })
                .collect(),
            false,
        ),
    ];
    for (label, path, lines, preview) in cases {
        let (_dir, state) = viewer_state("viewer-bench", path, lines, preview);
        let _ = inspector_viewer_body(&state, 420.0, 760.0);
        let reps = 20;
        let started = Instant::now();
        for _ in 0..reps {
            let _ = std::hint::black_box(inspector_viewer_body(&state, 420.0, 760.0));
        }
        println!(
            "viewer  {label:<30} {:>9.3} ms/frame",
            started.elapsed().as_secs_f64() * 1000.0 / f64::from(reps)
        );
    }
}

fn terminal_screen_cells(
    rows: usize,
    cols: usize,
    tick: usize,
) -> Vec<Vec<crate::terminal::TerminalCell>> {
    (0..rows)
        .map(|r| {
            let mut cells = Vec::with_capacity(cols);
            let line = format!(
                "   Compiling crate-{r}-{tick} v0.1.{} (/work/crates/crate-{r}) warning: unused variable `value_{r}`",
                r * 7 % 13
            );
            for (c, ch) in line.chars().chain(std::iter::repeat(' ')).take(cols).enumerate() {
                let mut cell = crate::terminal::TerminalCell {
                    ch,
                    ..Default::default()
                };
                if c < 12 {
                    cell.fg = Some((0, 200, 80));
                    cell.bold = true;
                } else if c > 60 && c < 90 {
                    cell.fg = Some((220, 180, 0));
                }
                cells.push(cell);
            }
            cells
        })
        .collect()
}

/// `cargo test --release -p lumen terminal_rows_bench -- --ignored --nocapture`
#[test]
#[ignore = "benchmark: run with --release --ignored --nocapture"]
fn terminal_rows_bench() {
    let rows = 45;
    let screens: Vec<_> = (0..40)
        .map(|tick| terminal_screen_cells(rows, 150, tick))
        .collect();
    let build = |cells: &[Vec<crate::terminal::TerminalCell>]| {
        let mut built = 0;
        for (index, row_cells) in cells.iter().enumerate() {
            let cursor = (index == 3).then_some(crate::view::terminal::CursorDraw {
                col: 5,
                shape: crate::terminal::CursorShape::Block,
                focused: true,
            });
            let el = terminal_row_el(
                row_cells,
                cursor,
                12.5,
                19.0,
                140,
                Color::rgb(200, 200, 200),
                None,
            );
            std::hint::black_box(&el);
            built += 1;
        }
        built
    };
    // Same screen every frame (idle redraw: hover, cursor blink).
    let _ = build(&screens[0]);
    let started = Instant::now();
    for _ in 0..50 {
        std::hint::black_box(build(&screens[0]));
    }
    println!(
        "terminal {rows} rows x 150 cols, unchanged screen   {:>9.3} ms/frame",
        started.elapsed().as_secs_f64() * 1000.0 / 50.0
    );
    // Streaming output: every frame a screen with new text (measure-cache misses).
    let started = Instant::now();
    for screen in &screens {
        std::hint::black_box(build(screen));
    }
    println!(
        "terminal {rows} rows x 150 cols, changing screen    {:>9.3} ms/frame",
        started.elapsed().as_secs_f64() * 1000.0 / screens.len() as f64
    );
}

static BLINK_VIEW_CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn counting_view(state: &State, cx: &mut lumen_framework::Cx<State>) -> El {
    BLINK_VIEW_CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    view(state, cx)
}

/// What an idle chat costs while the composer caret blinks: the loop below is the window host's
/// idle path (`on_tick`, `Runtime::frame`, sleep to the next timer), run for real seconds.
///
/// `LUMEN_HOME=/tmp/lumen-blink cargo test --release -p lumen caret_blink_bench -- --ignored --nocapture`
#[test]
#[ignore = "benchmark: run with --release --ignored --nocapture"]
fn caret_blink_bench() {
    use std::sync::atomic::Ordering;
    const SECONDS: f64 = 6.0;
    for count in [48usize, 600] {
        cache_reset();
        // `State::desktop` is the state the window runs (saves debounced, caret drawn); it reads
        // its data directory from `LUMEN_HOME`.
        let mut state = State::desktop();
        if let Some(session) = state.raw().sessions.first_mut() {
            session.messages = stress_messages(count);
        }
        let mut runtime = Runtime::new(state, counting_view, (1568.0, 1005.0), Env::default());
        runtime.state_mut().handle_resize(1568.0, 1005.0);
        runtime.state_mut().focus_composer();
        runtime.frame(0.0);
        // Settle the first frames (hydration, focus) before counting.
        for _ in 0..5 {
            if runtime.state_mut_clean().tick() {
                runtime.mark_dirty();
            }
            runtime.frame(0.016);
        }
        BLINK_VIEW_CALLS.store(0, Ordering::Relaxed);
        let (mut wakes, mut scene_updates) = (0u32, 0u32);
        let mut frame_time = std::time::Duration::ZERO;
        let began = Instant::now();
        let mut last = began;
        while began.elapsed().as_secs_f64() < SECONDS {
            let state_due = runtime.state().idle_poll_interval();
            let blink_due = runtime
                .next_blink_in()
                .map(std::time::Duration::from_secs_f64);
            let sleep = [state_due, blink_due]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(std::time::Duration::from_millis(500));
            std::thread::sleep(sleep);
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f32();
            last = now;
            let started = Instant::now();
            if runtime.state_mut_clean().tick() {
                runtime.mark_dirty();
            }
            let changed = runtime.frame(dt);
            frame_time += started.elapsed();
            wakes += 1;
            scene_updates += u32::from(changed);
        }
        let secs = began.elapsed().as_secs_f64();
        let views = BLINK_VIEW_CALLS.load(Ordering::Relaxed);
        println!(
            "{count:>4} msgs idle chat {secs:.1}s: {:.1} wakes/s, {:.1} scene updates/s, \
             {:.1} view builds/s, {:.3} ms per wake in frame()",
            f64::from(wakes) / secs,
            f64::from(scene_updates) / secs,
            views as f64 / secs,
            frame_time.as_secs_f64() * 1000.0 / f64::from(wakes.max(1)),
        );
    }
}

/// What one caret-blink flip costs the window host: `Runtime::frame` (patches the retained
/// scene), `render_hash` (the idle-frame gate) and the projection of the scene to the renderer at
/// the window scale (`refresh_scaled_scene`), per flip.
///
/// `LUMEN_HOME=/tmp/lumen-flip cargo test --release -p lumen blink_flip_host_bench -- --ignored --nocapture`
#[test]
#[ignore = "benchmark: run with --release --ignored --nocapture"]
fn blink_flip_host_bench() {
    for count in [48usize, 600] {
        cache_reset();
        let mut state = State::desktop();
        if let Some(session) = state.raw().sessions.first_mut() {
            session.messages = stress_messages(count);
        }
        let mut runtime = Runtime::new(state, view, (1568.0, 1005.0), Env::default());
        runtime.state_mut().handle_resize(1568.0, 1005.0);
        runtime.state_mut().focus_composer();
        runtime.frame(0.0);
        for _ in 0..5 {
            runtime.frame(0.016);
        }
        let mut projected = runtime.scene().scaled_for_render(2.0);
        let (mut flips, mut frame, mut hash, mut project) = (0u32, 0.0, 0.0, 0.0);
        for _ in 0..200 {
            let started = Instant::now();
            let changed = runtime.frame(0.54);
            frame += started.elapsed().as_secs_f64();
            if !changed {
                continue;
            }
            flips += 1;
            let started = Instant::now();
            std::hint::black_box(runtime.render_hash());
            hash += started.elapsed().as_secs_f64();
            let started = Instant::now();
            runtime.scene().scaled_for_render_into(2.0, &mut projected);
            project += started.elapsed().as_secs_f64();
        }
        let per = |total: f64| total * 1000.0 / f64::from(flips.max(1));
        println!(
            "{count:>4} msgs: {flips} flips, rects={} texts={} blinkers={}; per flip: frame {:.3} ms, \
             render_hash {:.3} ms, scaled_for_render_into {:.3} ms",
            projected.rects.len(),
            projected.texts.len(),
            runtime.scene().blinkers.len(),
            per(frame),
            per(hash),
            per(project),
        );
    }
}
