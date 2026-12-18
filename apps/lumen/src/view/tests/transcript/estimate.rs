//! How far the estimated heights of a long transcript are from the measured ones, per message
//! kind and width, and what that does to a scripted wheel scroll of the whole transcript.
//!
//! The estimator (`chat/estimate.rs`) is judged on messages it was not allowed to measure:
//! `report` lays the transcript out once at the bottom (what the first frame measures and the
//! calibration learns from), takes the estimates, then measures every message exactly.
use super::corpus::{Kind, Rng, corpus, corpus_state};
use super::*;
use crate::view::chat::layout::{calibration_reset, estimate_all};
use std::collections::BTreeMap;

/// Chat widths of the reports: very narrow to very wide.
const WIDTHS: [f32; 6] = [240.0, 360.0, 520.0, 760.0, 1100.0, 1800.0];

#[derive(Default, Clone)]
struct KindStats {
    count: usize,
    exact: f64,
    estimate: f64,
    /// Relative error of each message, `(estimate - exact) / exact`.
    errors: Vec<f64>,
    /// Largest absolute error of one message, px.
    max_px: f64,
}

impl KindStats {
    /// Net error of the kind's total: what a long run of such messages adds to the total.
    fn bias(&self) -> f64 {
        (self.estimate - self.exact) / self.exact.max(1.0)
    }

    fn mean_abs(&self) -> f64 {
        self.errors.iter().map(|e| e.abs()).sum::<f64>() / self.errors.len().max(1) as f64
    }

    fn p95_abs(&self) -> f64 {
        let mut abs: Vec<f64> = self.errors.iter().map(|e| e.abs()).collect();
        abs.sort_by(f64::total_cmp);
        abs.get(abs.len().saturating_sub(1) * 95 / 100)
            .copied()
            .unwrap_or(0.0)
    }

    fn max_abs(&self) -> f64 {
        self.errors.iter().map(|e| e.abs()).fold(0.0, f64::max)
    }
}

struct Report {
    width: f32,
    kinds: Vec<(Kind, KindStats)>,
    all: KindStats,
    /// Largest |sum of (estimate - exact)| over any prefix of the transcript, px.
    max_drift_px: f64,
}

impl Report {
    /// The drift as a share of the transcript.
    fn drift(&self) -> f64 {
        self.max_drift_px / self.all.exact.max(1.0)
    }
}

/// Estimate error over the messages outside the window the first frame measures (`learn`), or
/// over all of them from the priors alone.
fn report(messages: &[(Kind, Msg)], width: f32, learn: bool) -> Report {
    cache_reset();
    calibration_reset();
    let (_dir, state) = corpus_state("est-report", messages);
    let judged: Vec<bool> = if learn {
        let resolved = resolve_fixed(&state, width, 0.0);
        (0..messages.len())
            .map(|index| resolved.layout.is_estimated(index))
            .collect()
    } else {
        vec![true; messages.len()]
    };
    let session = &state.sessions()[0];
    let estimates = estimate_all(&state, session, 0, width);
    cache_reset();
    let exact = TranscriptLayout::measure(&state, session, 0, width);
    let mut kinds: BTreeMap<Kind, KindStats> = BTreeMap::new();
    let mut all = KindStats::default();
    let (mut drift, mut max_drift) = (0.0_f64, 0.0_f64);
    for (index, (kind, _)) in messages.iter().enumerate() {
        if !judged[index] {
            continue;
        }
        let exact_h = f64::from(exact.slot_height(index));
        let estimate = f64::from(estimates[index]);
        drift += estimate - exact_h;
        max_drift = max_drift.max(drift.abs());
        let error = (estimate - exact_h) / exact_h.max(1.0);
        for stats in [kinds.entry(*kind).or_default(), &mut all] {
            stats.count += 1;
            stats.exact += exact_h;
            stats.estimate += estimate;
            stats.errors.push(error);
            stats.max_px = stats.max_px.max((estimate - exact_h).abs());
        }
    }
    Report {
        width,
        kinds: kinds.into_iter().collect(),
        all,
        max_drift_px: max_drift,
    }
}

fn print_report(label: &str, report: &Report) {
    println!(
        "== {label} width {:>5.0}: {} msgs judged, exact {:.0} px, bias {:+.1} %, mean |err| {:.1} %, p95 {:.1} %, max {:.0} % ({:.0} px), max prefix drift {:.0} px ({:.1} % of total)",
        report.width,
        report.all.count,
        report.all.exact,
        report.all.bias() * 100.0,
        report.all.mean_abs() * 100.0,
        report.all.p95_abs() * 100.0,
        report.all.max_abs() * 100.0,
        report.all.max_px,
        report.max_drift_px,
        report.drift() * 100.0,
    );
    for (kind, stats) in &report.kinds {
        println!(
            "   {kind:<11?} n {:>4}  bias {:>+7.1} %  mean|err| {:>6.1} %  p95 {:>6.1} %  max {:>6.0} % ({:.0} px)",
            stats.count,
            stats.bias() * 100.0,
            stats.mean_abs() * 100.0,
            stats.p95_abs() * 100.0,
            stats.max_abs() * 100.0,
            stats.max_px,
        );
    }
}

/// The accuracy the estimator must keep: the whole run, then each kind with enough observations.
fn assert_accurate(report: &Report, seed: &str) {
    let at = format!("{seed} at {} px", report.width);
    let all = &report.all;
    assert!(
        all.bias().abs() <= 0.03,
        "{at}: total bias {:+.1} %",
        all.bias() * 100.0
    );
    assert!(
        all.mean_abs() <= 0.04,
        "{at}: mean error {:.1} %",
        all.mean_abs() * 100.0
    );
    assert!(
        all.p95_abs() <= 0.12,
        "{at}: p95 error {:.1} %",
        all.p95_abs() * 100.0
    );
    assert!(
        report.drift() <= 0.03,
        "{at}: cumulative drift {:.0} px = {:.1} % of the transcript",
        report.max_drift_px,
        report.drift() * 100.0
    );
    // One message is off by one wrapped line at most: a hard cap on the error.
    assert!(
        all.max_abs() <= 0.40,
        "{at}: worst message {:.0} %",
        all.max_abs() * 100.0
    );
    assert!(
        all.max_px <= 400.0,
        "{at}: worst message {:.0} px",
        all.max_px
    );
    for (kind, stats) in &report.kinds {
        if stats.count < 15 {
            continue;
        }
        assert!(
            stats.bias().abs() <= 0.10,
            "{at}: {kind:?} bias {:+.1} %",
            stats.bias() * 100.0
        );
        assert!(
            stats.mean_abs() <= 0.12,
            "{at}: {kind:?} mean error {:.1} %",
            stats.mean_abs() * 100.0
        );
    }
}

#[test]
fn estimates_stay_close_per_kind_at_narrow_widths() {
    let messages = corpus(600, 0x5eed_0001);
    for width in [WIDTHS[0], WIDTHS[1]] {
        assert_accurate(&report(&messages, width, true), "seed 1");
    }
}

#[test]
fn estimates_stay_close_per_kind_at_common_widths() {
    let messages = corpus(600, 0x5eed_0001);
    for width in [WIDTHS[2], WIDTHS[3]] {
        assert_accurate(&report(&messages, width, true), "seed 1");
    }
}

#[test]
fn estimates_stay_close_per_kind_at_wide_widths() {
    let messages = corpus(600, 0x5eed_0001);
    for width in [WIDTHS[4], WIDTHS[5]] {
        assert_accurate(&report(&messages, width, true), "seed 1");
    }
}

#[test]
fn the_priors_alone_are_already_accurate_and_unseen_texts_too() {
    // No learning (the model as shipped), and a corpus the constants were never fitted on.
    let messages = corpus(600, 0x00c0_ffee);
    for width in [360.0, 760.0, 1100.0] {
        assert_accurate(&report(&messages, width, false), "seed 2, priors only");
    }
}

#[test]
fn estimates_hold_on_the_repositorys_own_docs() {
    // Text nobody wrote for this test: looser bounds, the same shape of result.
    let messages = docs_corpus();
    if messages.len() < 100 {
        return;
    }
    for width in [360.0, 760.0, 1800.0] {
        let report = report(&messages, width, true);
        let all = &report.all;
        assert!(
            all.bias().abs() <= 0.06,
            "docs at {width}: bias {:+.1} %",
            all.bias() * 100.0
        );
        assert!(
            all.mean_abs() <= 0.08,
            "docs at {width}: mean {:.1} %",
            all.mean_abs() * 100.0
        );
        assert!(
            report.drift() <= 0.07,
            "docs at {width}: drift {:.1} %",
            report.drift() * 100.0
        );
        assert!(
            all.max_abs() <= 0.45,
            "docs at {width}: worst {:.0} %",
            all.max_abs() * 100.0
        );
    }
}

#[test]
fn estimates_follow_a_message_that_changes_when_details_open() {
    // The expanded state is part of the shape: opening a message's tool list and thought must
    // move its estimate by what it moves its measured height.
    cache_reset();
    calibration_reset();
    let messages = corpus(80, 0x5eed_0003);
    let index = messages
        .iter()
        .position(|(kind, _)| *kind == Kind::Tools)
        .expect("the corpus has a tool run");
    let (_dir, mut state) = corpus_state("est-expand", &messages);
    let session_id = state.sessions()[0].id.clone();
    let heights = |state: &State| {
        let estimate = estimate_all(state, &state.sessions()[0], 0, CHAT_W)[index];
        cache_reset();
        let exact =
            TranscriptLayout::measure(state, &state.sessions()[0], 0, CHAT_W).slot_height(index);
        (estimate, exact)
    };
    let (closed_estimate, closed_exact) = heights(&state);
    state.toggle_details(format!("{session_id}:{index}"));
    let (open_estimate, open_exact) = heights(&state);
    assert!(open_exact > closed_exact, "opening adds rows");
    for (estimate, exact) in [(closed_estimate, closed_exact), (open_estimate, open_exact)] {
        assert!(
            (estimate - exact).abs() <= exact * 0.10,
            "estimate {estimate}, exact {exact}"
        );
    }
}

#[test]
#[ignore = "utility: prints the estimate error report"]
fn estimate_error_report() {
    let messages = corpus(900, 0x5eed_0001);
    for learn in [false, true] {
        for width in WIDTHS {
            let label = if learn { "learned" } else { "prior  " };
            print_report(label, &report(&messages, width, learn));
        }
    }
}

#[test]
#[ignore = "utility: prints the estimate error on the repository's own docs"]
fn docs_estimate_error_report() {
    let messages = docs_corpus();
    println!("{} sections", messages.len());
    for width in WIDTHS {
        print_report("docs   ", &report(&messages, width, true));
    }
}

#[test]
#[ignore = "utility: prints the glyph widths the estimator hard-codes"]
fn glyph_width_table() {
    let mut out = String::new();
    for code in 0x20u8..=0x7e {
        let ch = char::from(code);
        // 40 repeats: the advance without the rounding of a single glyph.
        let width = text_width(&ch.to_string().repeat(40), 13.0, false) / 40.0;
        let _ = write!(out, "{width:.2}, ");
        if code % 12 == 0 {
            out.push('\n');
        }
    }
    println!("ASCII13 {out}");
    for ch in ['가', '漢', 'あ', 'é', '→', '…', '—', '😀'] {
        println!(
            "{ch}: {:.2}",
            text_width(&ch.to_string().repeat(40), 13.0, false) / 40.0
        );
    }
    println!("mono12 0: {:.3}", mono_width(&"0".repeat(40), 12.0) / 40.0);
    println!(
        "mono12 가: {:.3}",
        mono_width(&"가".repeat(40), 12.0) / 40.0
    );
}

#[test]
#[ignore = "utility: dumps the worst estimated messages of one kind (EST_KIND, EST_WIDTH, EST_DOCS)"]
fn worst_of_kind() {
    let docs = std::env::var("EST_DOCS").is_ok();
    let kind = match std::env::var("EST_KIND").as_deref() {
        Ok("TableWide") => Kind::TableWide,
        Ok("Note") => Kind::Note,
        Ok("UserCjk") => Kind::UserCjk,
        Ok("Korean") => Kind::Korean,
        Ok("Tools") => Kind::Tools,
        Ok("Prose") => Kind::Prose,
        _ => Kind::LongToken,
    };
    let kind = if docs { Kind::Prose } else { kind };
    let width: f32 = std::env::var("EST_WIDTH")
        .ok()
        .and_then(|w| w.parse().ok())
        .unwrap_or(760.0);
    let messages = if docs {
        docs_corpus()
    } else {
        corpus(900, 0x5eed_0001)
    };
    cache_reset();
    calibration_reset();
    let (_dir, state) = corpus_state("est-worst", &messages);
    let session = &state.sessions()[0];
    let estimates = estimate_all(&state, session, 0, width);
    let exact = TranscriptLayout::measure(&state, session, 0, width);
    let mut rows: Vec<(f32, usize)> = messages
        .iter()
        .enumerate()
        .filter(|(_, (k, _))| *k == kind)
        .map(|(i, _)| {
            (
                (estimates[i] - exact.slot_height(i)) / exact.slot_height(i),
                i,
            )
        })
        .collect();
    rows.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
    for (err, index) in rows.iter().take(4) {
        println!(
            "#{index} err {:+.1}% est {:.0} exact {:.0}\n{}\n",
            err * 100.0,
            estimates[*index],
            exact.slot_height(*index),
            messages[*index]
                .1
                .text
                .chars()
                .take(1500)
                .collect::<String>()
        );
    }
}

// ---- real text --------------------------------------------------------------------------------

/// The repository's own Markdown (README and docs, English and Korean, with tables, code, lists)
/// cut at `## ` headings: assistant messages of text nobody wrote for this test, and every
/// fifth one cut down to a user-sized first paragraph.
fn docs_corpus() -> Vec<(Kind, Msg)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![root.join("README.md")];
    for dir in [
        "docs/refactor",
        "docs/architecture",
        "docs/design",
        "docs/agent",
    ] {
        if let Ok(entries) = std::fs::read_dir(root.join(dir)) {
            let mut paths: Vec<_> = entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
                .collect();
            paths.sort();
            files.extend(paths);
        }
    }
    let mut out = Vec::new();
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        for (n, section) in text.split("\n## ").enumerate() {
            let section = section.trim();
            if section.is_empty() {
                continue;
            }
            let body = if n == 0 {
                section.to_owned()
            } else {
                format!("## {section}")
            };
            if out.len() % 5 == 3 {
                let first = body.split("\n\n").next().unwrap_or("").to_owned();
                out.push((Kind::UserLong, Msg::user(first)));
            } else {
                out.push((Kind::Prose, Msg::assistant(body)));
            }
        }
    }
    out
}

// ---- scripted wheel scroll --------------------------------------------------------------------

/// What a scripted wheel scroll did to the view.
#[derive(Debug, Default)]
struct Walk {
    frames: usize,
    /// Largest distance (px) the first visible row was off from where the wheel put it.
    max_jump: f32,
    /// Largest change of the total (px) between two frames.
    max_total_step: f32,
    /// Largest move of the scrollbar thumb on a `VIEW_H` track that the wheel did not cause.
    max_thumb_jump: f32,
    first_total: f32,
    last_total: f32,
    estimated_first: usize,
    estimated_last: usize,
    reached_top: bool,
    reached_bottom: bool,
}

impl Walk {
    /// The total drifted from the first estimate to the measured one, as a share.
    fn total_drift(&self) -> f32 {
        (self.first_total - self.last_total).abs() / self.last_total.max(1.0)
    }
}

/// Drive the tracked layout like the app does: each frame the state takes a wheel delta
/// (`next` gets the last frame and returns it, positive scrolls up, `None` stops), the layout
/// resolves with anchoring, and the view is checked against where the wheel put it.
fn wheel_script(
    messages: &[(Kind, Msg)],
    width: f32,
    mut next: impl FnMut(&Resolved, usize) -> Option<f32>,
) -> Walk {
    cache_reset();
    calibration_reset();
    let (_dir, mut state) = corpus_state("est-wheel", messages);
    let resolve = |state: &State| {
        TranscriptLayout::resolve(
            state,
            &state.sessions()[0],
            0,
            width,
            VIEW_H,
            ScrollSource::Tracked,
        )
    };
    let mut resolved = resolve(&state);
    let mut walk = Walk {
        first_total: resolved.layout.total(),
        estimated_first: resolved.layout.estimated(),
        ..Walk::default()
    };
    let at = |resolved: &Resolved| {
        let top = resolved.layout.scroll_top(VIEW_H, resolved.scroll_up);
        (resolved.layout.locate(top), resolved.layout.total())
    };
    let ((mut message, mut offset), mut total) = at(&resolved);
    while let Some(wheel) = next(&resolved, walk.frames) {
        state.handle_scroll(wheel);
        resolved = resolve(&state);
        walk.frames += 1;
        let ((now_message, now_offset), now_total) = at(&resolved);
        let top = resolved.layout.scroll_top(VIEW_H, resolved.scroll_up);
        let max_scroll = (now_total - VIEW_H).max(0.0);
        // Where the row that was first stands after the wheel moved by `wheel`, in today's
        // coordinates; the ends clamp.
        let expected =
            (resolved.layout.slot_start(message) + offset - wheel).clamp(0.0, max_scroll);
        let at_end = top <= 0.5 || top >= max_scroll - 0.5;
        if !at_end {
            walk.max_jump = walk.max_jump.max((top - expected).abs());
            // The thumb sits at `top / max_scroll` of its track, so a revised total moves it
            // even when the viewport did not.
            let max_before = (total - VIEW_H).max(1.0);
            let moved = (expected / max_scroll.max(1.0) - expected / max_before) * VIEW_H;
            walk.max_thumb_jump = walk.max_thumb_jump.max(moved.abs());
        }
        walk.max_total_step = walk.max_total_step.max((now_total - total).abs());
        (message, offset, total) = (now_message, now_offset, now_total);
        walk.estimated_last = resolved.layout.estimated();
        walk.last_total = now_total;
        walk.reached_top |= top <= 0.5;
        walk.reached_bottom |= resolved.scroll_up <= 0.5 && walk.reached_top;
    }
    walk
}

/// Up to the first row in wheel steps of `step`, then back down to the bottom.
fn wheel_walk(messages: &[(Kind, Msg)], width: f32, step: f32) -> Walk {
    let budget = 100_000;
    let mut phase_down = false;
    wheel_script(messages, width, |resolved, frame| {
        let top = resolved.layout.scroll_top(VIEW_H, resolved.scroll_up);
        if frame >= budget {
            return None;
        }
        if !phase_down {
            if frame > 0 && top <= 0.5 {
                phase_down = true;
            } else {
                return Some(step);
            }
        }
        (resolved.scroll_up > 0.5).then_some(-step)
    })
}

/// The bounds a scripted wheel scroll must keep.
fn assert_smooth(walk: &Walk, at: &str) {
    assert!(walk.reached_top && walk.reached_bottom, "{at}: {walk:?}");
    assert!(
        walk.max_jump <= 0.5,
        "{at}: the first row jumped {} px ({walk:?})",
        walk.max_jump
    );
    assert!(
        walk.max_thumb_jump <= 4.0,
        "{at}: the scrollbar thumb jumped {} px ({walk:?})",
        walk.max_thumb_jump
    );
    assert!(
        walk.total_drift() <= 0.025,
        "{at}: the total moved {:.1} % over the walk ({walk:?})",
        walk.total_drift() * 100.0
    );
    assert!(
        walk.max_total_step <= walk.last_total * 0.006,
        "{at}: the total moved {} px in one frame ({walk:?})",
        walk.max_total_step
    );
    // Walking the whole transcript measured it all.
    assert_eq!(walk.estimated_last, 0, "{at}: {walk:?}");
    assert!(walk.estimated_first > 300, "{at}: {walk:?}");
}

macro_rules! wheel_walk_at {
    ($name:ident, $width:expr) => {
        #[test]
        fn $name() {
            let messages = corpus(400, 0x5eed_0002);
            let walk = wheel_walk(&messages, $width, 240.0);
            assert_smooth(&walk, concat!("width ", stringify!($width)));
        }
    };
}

wheel_walk_at!(
    wheel_scrolling_the_whole_transcript_does_not_jump_at_240,
    240.0
);
wheel_walk_at!(
    wheel_scrolling_the_whole_transcript_does_not_jump_at_360,
    360.0
);
wheel_walk_at!(
    wheel_scrolling_the_whole_transcript_does_not_jump_at_520,
    520.0
);
wheel_walk_at!(
    wheel_scrolling_the_whole_transcript_does_not_jump_at_760,
    760.0
);
wheel_walk_at!(
    wheel_scrolling_the_whole_transcript_does_not_jump_at_1100,
    1100.0
);
wheel_walk_at!(
    wheel_scrolling_the_whole_transcript_does_not_jump_at_1800,
    1800.0
);

#[test]
fn wheel_scrolling_2000_messages_does_not_jump() {
    // Steps a little under the exact window (1.5 views = 1134 px), so each frame brings new
    // estimated rows into it.
    let messages = corpus(2000, 0x5eed_0004);
    let walk = wheel_walk(&messages, CHAT_W, 1000.0);
    assert_smooth(&walk, "2000 messages");
}

#[test]
fn wheel_steps_of_every_size_never_move_the_first_row() {
    // Notch-sized steps up to page jumps wider than the exact window, up and down in mixed
    // order: the row at the top stays where the wheel put it whatever the estimates did.
    let messages = corpus(600, 0x5eed_0005);
    let mut rng = Rng::new(7);
    let steps: Vec<f32> = (0..900)
        .map(|n| {
            let size = [53.0, 120.0, 240.0, 600.0, 1400.0, 3200.0][rng.range(0, 5)];
            // Mostly up in the first half, mostly down in the second.
            let up = if n < 450 {
                rng.range(0, 9) < 8
            } else {
                rng.range(0, 9) < 2
            };
            if up { size } else { -size }
        })
        .collect();
    let walk = wheel_script(&messages, 640.0, |_, frame| steps.get(frame).copied());
    assert_eq!(walk.frames, 900);
    assert!(walk.max_jump <= 0.5, "{walk:?}");
    assert!(walk.max_thumb_jump <= 4.0, "{walk:?}");
}

#[test]
fn wheel_steps_in_notches_keep_the_row_under_the_pointer_still() {
    // 53 px notches (a mouse wheel) from the bottom up through the exact window and beyond.
    let messages = corpus(400, 0x5eed_0006);
    let walk = wheel_script(&messages, CHAT_W, |_, frame| (frame < 1500).then_some(53.0));
    assert_eq!(walk.frames, 1500);
    assert!(walk.max_jump <= 0.5, "{walk:?}");
}

#[test]
fn the_first_wheel_step_up_from_the_bottom_does_not_jump() {
    // A pinned transcript has no row to hold on to until the wheel moves it: the window the
    // first step opens above the bottom replaces estimates, so the total moves under the
    // viewport (this was a 125 px jump with the anchor recorded only off the bottom).
    let mut worst = 0.0_f32;
    for seed in 10..16 {
        let messages = corpus(120, seed);
        for width in [300.0, 640.0, 1200.0] {
            let walk = wheel_script(&messages, width, |_, frame| (frame < 6).then_some(97.0));
            worst = worst.max(walk.max_jump);
        }
    }
    assert!(worst <= 0.5, "the view jumped {worst} px");
}

#[test]
#[ignore = "utility: prints the wheel walk numbers"]
fn wheel_walk_report() {
    let messages = corpus(400, 0x5eed_0002);
    for width in WIDTHS {
        let started = std::time::Instant::now();
        let walk = wheel_walk(&messages, width, 240.0);
        println!(
            "wheel width {width:>5.0}: {walk:?} in {:?}",
            started.elapsed()
        );
    }
}

#[test]
fn the_shape_cache_stays_bounded_over_five_hundred_sessions() {
    use crate::view::chat::estimate::{shapes_cap, shapes_len, warm_shape};
    cache_reset();
    let msg = Msg::assistant(
        "## Heading\n\nA paragraph with `inline code` and **bold** words.\n\n- one\n- two\n\n| a | b |\n|---|---|\n| 1 | 2 |",
    );
    const SESSIONS: u64 = 500;
    const PER_SESSION: usize = 40;
    for session in 0..SESSIONS {
        for index in 0..PER_SESSION {
            warm_shape(session, index, session * 100 + index as u64, &msg, session);
        }
        assert!(
            shapes_len() <= shapes_cap(),
            "session {session}: {} shapes",
            shapes_len()
        );
    }
    assert!(
        shapes_len() <= 2048,
        "stale sessions still occupy {} shapes",
        shapes_len()
    );
}
