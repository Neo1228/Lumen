use super::*;
use std::fmt::Write as _;

const CHAT_W: f32 = 760.0;
const VIEW_H: f32 = 828.0 - 72.0;

/// Deterministic markdown-rich conversation: alternating user / assistant turns; assistants carry
/// a heading, prose, bullets, a fenced block, a quote and a table; some have tools and thoughts.
pub(super) fn stress_messages(count: usize) -> Vec<Msg> {
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        if i % 11 == 10 {
            out.push(Msg::system(format!(
                "Rewound to message {i}; the transcript continues from here after the change."
            )));
        } else if i % 2 == 0 {
            out.push(Msg::user(format!(
                "Question {i}: why does the event stream drop after the laptop sleeps, and how do we make the reconnect backoff visible in the sidebar? {}",
                "Also check the cursor. ".repeat(i % 5)
            )));
        } else {
            let mut text = format!(
                "## Finding {i}\n\nThe stream stalls because the reconnect timer is never re-armed after sleep; see `state.rs` and `view::transcript_column` for the `{i}` path. Words keep going so that this paragraph wraps over several lines at the chat width we use.\n\n- first point about the cache ({i})\n- second point with `inline code` and **bold text** that wraps when it is long enough to need it\n- third\n\n"
            );
            let _ = write!(
                text,
                "```rust\nfn handle(event: Event) -> Result<(), Error> {{\n    let value = event.payload()?; // {i}\n    state.apply(value);\n    Ok(())\n}}\n```\n\n> quoted advice {i}\n\n| a | b |\n|---|---|\n| 1 | two |\n\nClosing paragraph {i}."
            );
            let mut msg = Msg::assistant(text);
            if i % 6 == 1 {
                msg.tools = vec![
                    note("read", "crates/ui/src/lib.rs", "completed"),
                    note("bash", "cargo test", "completed"),
                ];
            }
            if i % 10 == 1 {
                msg.thought = "Check the timer first, then the sidebar.".repeat(4);
                msg.thought_secs = Some(7);
            }
            out.push(msg);
        }
    }
    out
}

pub(super) fn stress_state(name: &str, count: usize) -> (TempDir, State) {
    let dir = temp_dir(name);
    // Benchmarks may point `LUMEN_BENCH_STORE` at a crafted `sessions.json` (real-size messages).
    if count == usize::MAX
        && let Ok(store) = std::env::var("LUMEN_BENCH_STORE")
    {
        let _ = std::fs::copy(store, dir.join("sessions.json"));
        let state = State::new_with_data_dir(dir.to_path_buf());
        return (dir, state);
    }
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages = stress_messages(count);
    }
    (dir, state)
}

/// Structural dump of an element subtree: everything the scene, hit-testing and a11y derive from.
fn dump(el: &El, out: &mut String) {
    let _ = write!(
        out,
        "{:?}|{:?}|{:?}|{:?}|{:?}|{}|{}(",
        el.kind,
        el.style,
        el.key,
        el.role,
        el.label,
        el.checked.map_or(2, u8::from),
        el.focusable
    );
    for child in &el.children {
        dump(child, out);
    }
    out.push(')');
}

fn dumped(children: &[El]) -> String {
    let mut out = String::new();
    for child in children {
        dump(child, &mut out);
        out.push('\n');
    }
    out
}

fn lazy_children(state: &State, chat_w: f32, view_h: f32, scroll_up: f32) -> (f32, Vec<El>) {
    let session = &state.sessions()[0];
    let layout = TranscriptLayout::measure(state, session, 0, chat_w);
    let total = layout.total();
    (
        total,
        layout.slice(state, session, 0, chat_w, window(view_h, scroll_up)),
    )
}

fn full_children(state: &State, chat_w: f32, view_h: f32, scroll_up: f32) -> (f32, Vec<El>) {
    let session = &state.sessions()[0];
    let items = build_items(state, session, 0, chat_w);
    let total = items.iter().map(|(h, _)| *h).sum::<f32>();
    (total, slice_items(items, chat_w, view_h, scroll_up))
}

#[test]
fn layout_memo_counts_hits_and_misses_per_invalidation_rule() {
    cache_reset();
    let (_dir, mut state) = stress_state("memo-stats", 40);
    let count = state.sessions()[0].messages.len() as u64;
    let measure = |state: &State, width: f32| {
        TranscriptLayout::measure(state, &state.sessions()[0], 0, width).total()
    };
    let delta = |before: CacheStats| {
        let now = cache_stats();
        (now.hits - before.hits, now.misses - before.misses)
    };

    let before = cache_stats();
    let total = measure(&state, CHAT_W);
    assert_eq!(delta(before), (0, count), "cold pass misses every message");
    assert_eq!(cache_stats().entries as u64, count);

    let before = cache_stats();
    assert_eq!(measure(&state, CHAT_W), total);
    assert_eq!(delta(before), (count, 0), "warm pass hits every message");

    let before = cache_stats();
    *state.raw().hovered = Some("msg.hit.3.x.0".into());
    measure(&state, CHAT_W);
    assert_eq!(
        delta(before),
        (count, 0),
        "hover never invalidates a height"
    );

    let before = cache_stats();
    measure(&state, CHAT_W - 100.0);
    assert_eq!(
        delta(before),
        (0, count),
        "a new width re-lays out every message"
    );
    let before = cache_stats();
    measure(&state, CHAT_W);
    assert_eq!(
        delta(before),
        (count, 0),
        "the previous width is still memoised"
    );

    let before = cache_stats();
    state.raw().sessions[0].messages[5]
        .text
        .push_str(" streamed tail");
    measure(&state, CHAT_W);
    assert_eq!(
        delta(before),
        (count - 1, 1),
        "one edited message, one miss"
    );

    // Equal-length in-place edit: same length, different bytes.
    let before = cache_stats();
    let text = &mut state.raw().sessions[0].messages[7].text;
    let flipped = if text.starts_with("Find") {
        "Fund"
    } else {
        "Zzzz"
    };
    text.replace_range(0..4, flipped);
    measure(&state, CHAT_W);
    assert_eq!(delta(before), (count - 1, 1), "same-length edit is seen");

    let before = cache_stats();
    let key = format!("{}:{}", state.sessions()[0].id, 1);
    state.raw().expanded_details.insert(key);
    measure(&state, CHAT_W);
    assert_eq!(
        delta(before),
        (count - 1, 1),
        "expanding a message re-lays out only it"
    );

    // Code wrap: message 3 (assistant, index odd) holds one fenced block.
    let before = cache_stats();
    let Some((lang, source)) = crate::markdown::parse_blocks(&state.sessions()[0].messages[3].text)
        .into_iter()
        .find_map(|block| match block {
            Block::Code { lang, source } => Some((lang, source)),
            _ => None,
        })
    else {
        panic!("message 3 has a fenced block");
    };
    state.toggle_code_wrap(&stable_key("code.wrap", &source, &lang, 0));
    measure(&state, CHAT_W);
    assert_eq!(
        delta(before),
        (count - 1, 1),
        "wrap toggle re-lays out only its message"
    );

    let before = cache_stats();
    state.raw().sessions[0]
        .messages
        .push(Msg::assistant("one more"));
    measure(&state, CHAT_W);
    assert_eq!(
        delta(before),
        (count, 1),
        "an appended message is the only miss"
    );

    // Busy toggles the row-action items (heights change); both variants stay memoised.
    let before = cache_stats();
    state.simulate_turn(None);
    measure(&state, CHAT_W);
    let (_, busy_misses) = delta(before);
    assert!(busy_misses > 0, "removing row actions changes heights");
    let before = cache_stats();
    state.end_simulated_turn();
    measure(&state, CHAT_W);
    assert_eq!(
        delta(before).1,
        0,
        "the interactive variant is still memoised"
    );
}

#[test]
fn memoised_total_equals_the_full_build_total_bit_for_bit() {
    cache_reset();
    let (_dir, state) = stress_state("memo-total", 60);
    for pass in 0..2 {
        let (lazy_total, _) = lazy_children(&state, CHAT_W, VIEW_H, 0.0);
        let (full_total, _) = full_children(&state, CHAT_W, VIEW_H, 0.0);
        assert_eq!(lazy_total.to_bits(), full_total.to_bits(), "pass {pass}");
    }
    assert_eq!(cache_stats().misses, 60, "second pass came from the memo");
}

#[test]
fn sliced_transcript_matches_the_full_build_for_visible_items() {
    cache_reset();
    let (_dir, mut state) = stress_state("slice-eq", 120);
    // Vary the state that shapes the transcript: expansions, a streaming tail, wrap toggle,
    // hover inside a message group, busy (no row actions).
    let sid = state.sessions()[0].id.clone();
    state.raw().expanded_details.insert(format!("{sid}:1"));
    state.raw().expanded_details.insert(format!("{sid}:61"));
    *state.raw().hovered = Some(format!("msg.hit.9.{sid}.0"));
    for (busy, hovered) in [
        (false, None),
        (false, Some(format!("msg.act.9.{sid}.copy"))),
        (true, None),
    ] {
        set_busy(&mut state, busy);
        *state.raw().hovered = hovered.or_else(|| Some(format!("msg.hit.9.{sid}.0")));
        let (total, _) = full_children(&state, CHAT_W, VIEW_H, 0.0);
        let max_scroll = (total - VIEW_H).max(0.0);
        for scroll_up in [
            0.0,
            0.4,
            1.0,
            137.5,
            max_scroll * 0.25,
            max_scroll * 0.5,
            max_scroll - 0.25,
            max_scroll,
            max_scroll + 500.0,
        ] {
            let (lazy_total, lazy) = lazy_children(&state, CHAT_W, VIEW_H, scroll_up);
            let (full_total, full) = full_children(&state, CHAT_W, VIEW_H, scroll_up);
            assert_eq!(
                lazy_total.to_bits(),
                full_total.to_bits(),
                "total at {scroll_up}"
            );
            assert!(!lazy.is_empty() || total <= 0.0);
            assert_eq!(lazy.len(), full.len(), "visible item count at {scroll_up}");
            assert_eq!(
                dumped(&lazy),
                dumped(&full),
                "scroll_up {scroll_up}, busy {busy}"
            );
        }
    }
}

#[test]
fn sliced_transcript_follows_streamed_edits_through_a_warm_memo() {
    cache_reset();
    let (_dir, mut state) = stress_state("slice-stream", 60);
    let _ = lazy_children(&state, CHAT_W, VIEW_H, 0.0);
    let last = state.sessions()[0].messages.len() - 1;
    state.simulate_turn(Some((0, last)));
    for step in 0..6 {
        let tail = format!(
            "\n\nstreamed paragraph {step} that is long enough to wrap onto a second line of the chat lane at this width."
        );
        state.raw().sessions[0].messages[last].text.push_str(&tail);
        let (lazy_total, lazy) = lazy_children(&state, CHAT_W, VIEW_H, 0.0);
        let (full_total, full) = full_children(&state, CHAT_W, VIEW_H, 0.0);
        assert_eq!(lazy_total.to_bits(), full_total.to_bits(), "step {step}");
        assert_eq!(dumped(&lazy), dumped(&full), "step {step}");
    }
}

/// Structure fingerprint of the full transcript build at several widths and states; run it in two
/// trees (`-- --ignored --nocapture`) to prove a refactor left the element tree untouched.
#[test]
#[ignore = "utility: prints a structure hash"]
fn transcript_structure_hash() {
    use std::hash::{Hash, Hasher};
    let rich = "# Title\n\nIntro with `code`, **bold** and a path `src/main.rs:12`.\n\n> a quoted line that is long enough to wrap across the narrow chat lane for sure\n\n1. one\n2. two\n\n- bullet **bold** item that wraps wrapping wrapping wrapping wrapping wrapping wrapping\n- second\n\n| name | value |\n|---|---|\n| alpha | a much longer cell value that wraps |\n| beta | 2 |\n\n```\nuntagged block\n```\n\n```rust\nfn long() { let x = \"a very long line that should wrap at narrow widths because it is long\"; }\n```\n\n### Small heading\n\n#### Four\n\nTail paragraph.";
    let (_dir, mut state) = stress_state("struct-hash", 40);
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.push(Msg::assistant(rich));
        session.messages.push(Msg::assistant(rich));
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let sid = state.sessions()[0].id.clone();
    for width in [320.0_f32, 520.0, 760.0, 1100.0] {
        for (busy, hovered) in [
            (false, None),
            (true, None),
            (false, Some(format!("msg.hit.41.{sid}.0"))),
            (false, Some("subagents.toggle".to_owned())),
        ] {
            set_busy(&mut state, busy);
            *state.raw().hovered = hovered;
            let items = build_items(&state, &state.sessions()[0], 0, width);
            for (height, el) in &items {
                height.to_bits().hash(&mut hasher);
                let mut out = String::new();
                dump(el, &mut out);
                // Session ids embed the wall clock.
                out.replace(&sid, "SID").hash(&mut hasher);
            }
        }
    }
    println!("STRUCTURE-HASH {:016x}", hasher.finish());
}

/// Toggle the "a turn is running" flag the way the app does, through its public entry points.
fn set_busy(state: &mut State, busy: bool) {
    if busy {
        state.simulate_turn(None);
    } else {
        state.end_simulated_turn();
    }
}

pub(super) mod corpus;
mod estimate;

// ---- estimated heights (long transcripts) -----------------------------------------------------

use crate::view::chat::layout::{Resolved, ScrollSource};

/// `dump` text with every `y: <float>` rounded to whole pixels.
fn rounded_positions(dump: &str) -> String {
    let mut out = String::with_capacity(dump.len());
    let mut rest = dump;
    while let Some(at) = rest.find("y: ") {
        let (head, tail) = rest.split_at(at + 3);
        out.push_str(head);
        let end = tail.find([' ', ',', '}']).unwrap_or(tail.len());
        match tail[..end].parse::<f32>() {
            Ok(value) => {
                let _ = write!(out, "{:.0}", value.round());
            }
            Err(_) => out.push_str(&tail[..end]),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

fn resolve_fixed(state: &State, width: f32, scroll_up: f32) -> Resolved {
    TranscriptLayout::resolve(
        state,
        &state.sessions()[0],
        0,
        width,
        VIEW_H,
        ScrollSource::Fixed(scroll_up),
    )
}

#[test]
fn short_transcripts_are_measured_exactly_whatever_the_scroll() {
    cache_reset();
    let (_dir, state) = stress_state("est-short", 48);
    let exact = TranscriptLayout::measure(&state, &state.sessions()[0], 0, CHAT_W);
    cache_reset();
    for scroll_up in [0.0, 500.0, 5_000.0] {
        let resolved = resolve_fixed(&state, CHAT_W, scroll_up);
        assert_eq!(resolved.layout.estimated(), 0, "scroll {scroll_up}");
        assert_eq!(resolved.layout.total().to_bits(), exact.total().to_bits());
    }
}

#[test]
fn a_long_transcript_slices_the_rows_the_full_build_would_show() {
    let (_dir, state) = stress_state("est-eq", 300);
    let session = &state.sessions()[0];
    let full_total = TranscriptLayout::measure(&state, session, 0, CHAT_W).total();
    for scroll_up in [
        0.0,
        1.0,
        900.0,
        full_total * 0.3,
        full_total * 0.5,
        full_total * 0.9,
        full_total,
    ] {
        cache_reset();
        let resolved = resolve_fixed(&state, CHAT_W, scroll_up);
        assert!(resolved.layout.estimated() > 200, "scroll {scroll_up}");
        let top = resolved.layout.scroll_top(VIEW_H, resolved.scroll_up);
        let (message, offset) = resolved.layout.locate(top);
        let lazy = resolved.layout.slice(
            &state,
            session,
            0,
            CHAT_W,
            window(VIEW_H, resolved.scroll_up),
        );
        cache_reset();
        let exact = TranscriptLayout::measure(&state, session, 0, CHAT_W);
        let exact_top = exact.slot_start(message) + offset;
        let full = slice_items(
            build_items(&state, session, 0, CHAT_W),
            CHAT_W,
            VIEW_H,
            exact.total() - VIEW_H - exact_top,
        );
        assert!(!lazy.is_empty());
        // Positions agree to float rounding of a six-figure total; compare them to the pixel.
        assert_eq!(
            rounded_positions(&dumped(&lazy)),
            rounded_positions(&dumped(&full)),
            "scroll_up {scroll_up}"
        );
    }
}

#[test]
fn a_width_change_in_a_600_message_chat_measures_only_the_window() {
    cache_reset();
    let (_dir, state) = stress_state("est-width", 600);
    let mut worst = 0;
    for step in 0..6 {
        let resolved = resolve_fixed(&state, CHAT_W - step as f32 * 7.0, 0.0);
        // `estimated` counts the messages nobody built at this width.
        worst = worst.max(600 - resolved.layout.estimated());
    }
    // The old path built all 600 messages at every new width (see `bench`: 1.2 s on a store of
    // real-size messages); the window is a few screens.
    assert!(worst <= 60, "built {worst} of 600 messages at one width");
}

#[test]
fn estimates_put_the_total_near_the_exact_total() {
    cache_reset();
    let (_dir, state) = stress_state("est-total", 400);
    let estimated = resolve_fixed(&state, CHAT_W, 0.0).layout.total();
    cache_reset();
    let exact = TranscriptLayout::measure(&state, &state.sessions()[0], 0, CHAT_W).total();
    let error = (estimated - exact).abs() / exact;
    // 30 % with the one-curve model; the structural estimator is within a few percent
    // (`estimate.rs` pins it per message kind and width).
    assert!(error < 0.03, "estimated {estimated}, exact {exact}");
}

#[test]
fn the_first_visible_row_stays_put_while_estimates_become_exact() {
    cache_reset();
    let (_dir, mut state) = stress_state("est-anchor", 400);
    let tracked = |state: &State| {
        TranscriptLayout::resolve(
            state,
            &state.sessions()[0],
            0,
            CHAT_W,
            VIEW_H,
            ScrollSource::Tracked,
        )
    };
    let _ = tracked(&state);
    // Scroll far up in big steps, then back down a little at a time through rows that are still
    // estimates: every step the viewport must move by exactly the wheel step.
    // The jumps are wider than the measured window, so the rows between them stay estimates.
    for _ in 0..6 {
        state.handle_scroll(9_000.0);
        let _ = tracked(&state);
    }
    let mut last: Option<(usize, f32)> = None;
    let mut replaced = 0;
    let mut previous_estimated = usize::MAX;
    for frame in 0..120 {
        state.handle_scroll(-120.0);
        let resolved = tracked(&state);
        let top = resolved.layout.scroll_top(VIEW_H, resolved.scroll_up);
        if let Some((message, offset)) = last {
            let expected = resolved.layout.slot_start(message) + offset + 120.0;
            assert!(
                (top - expected).abs() < 1.0,
                "frame {frame}: the viewport jumped by {} px",
                top - expected
            );
        }
        last = Some(resolved.layout.locate(top));
        if resolved.layout.estimated() < previous_estimated {
            replaced += 1;
        }
        previous_estimated = resolved.layout.estimated();
    }
    assert!(replaced > 10, "the walk crossed too few estimated rows");
}

#[test]
fn staying_pinned_to_the_bottom_survives_growth_and_estimates() {
    cache_reset();
    let (_dir, mut state) = stress_state("est-pinned", 400);
    let resolve = |state: &State| {
        TranscriptLayout::resolve(
            state,
            &state.sessions()[0],
            0,
            CHAT_W,
            VIEW_H,
            ScrollSource::Tracked,
        )
    };
    assert!(resolve(&state).scroll_up <= 0.5);
    state.raw().sessions[0].messages.push(Msg::assistant(
        "a new answer\n\nwith a second paragraph that wraps over the lane for a few lines of text.",
    ));
    let resolved = resolve(&state);
    assert!(resolved.scroll_up <= 0.5, "still at the bottom");
    let top = resolved.layout.scroll_top(VIEW_H, resolved.scroll_up);
    assert!((top + VIEW_H - resolved.layout.total()).abs() < 0.5);
}

#[test]
fn selecting_everything_in_a_long_chat_copies_rows_that_were_never_measured() {
    cache_reset();
    let (_dir, mut state) = stress_state("est-select", 600);
    state.chat_select_all();
    let mut runtime = Runtime::new(state, view, (1512.0, 948.0), Env::default());
    runtime.frame(0.0);
    let text = runtime.state().chat_selection_text().expect("a selection");
    assert!(text.starts_with("Question 0:"), "first message is copied");
    assert!(
        text.contains("Closing paragraph 599."),
        "last message is copied"
    );
    assert!(
        text.contains("Closing paragraph 301."),
        "an unmeasured middle message"
    );
    // The visible rows still report their geometry and paint the selection.
    let tree = runtime.tree_text().to_owned();
    let (x, y, _, h) = tree_rect(&tree, "\"Closing paragraph 599.\"");
    assert!(runtime.state().selectable_text_at(x + 4.0, y + h * 0.5));
}
