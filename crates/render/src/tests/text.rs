#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use crate::text::{ellipsize_to_width, measure_text, text_key};
use lumen_ui::Rect;
use lumen_ui::{Color, TextPrimitive};

#[test]
fn measure_text_handles_degenerate_inputs() {
    assert_eq!(measure_text("", 14.0, false, false), 0.0);
    for size in [0.0, -3.0, f32::NAN, f32::INFINITY] {
        let w = measure_text("hello", size, false, false);
        assert!(w.is_finite() && w >= 0.0, "size {size}: {w}");
    }
    let long = "a".repeat(20_000);
    let w = measure_text(&long, 13.0, false, false);
    assert!(w.is_finite() && w > 1000.0);
    // Cached second call is identical.
    assert_eq!(w, measure_text(&long, 13.0, false, false));
}

#[test]
fn text_key_tracks_shape_not_position_or_color() {
    let text = |content: &str, x: f32, height: f32, color: Color| {
        TextPrimitive::new(Rect::new(x, 0.0, 50.0, height), content, 14.0, color)
    };
    let base = text_key(&text("hello", 0.0, 20.0, Color::rgb(255, 255, 255)));
    assert_eq!(
        base,
        text_key(&text("hello", 40.0, 20.0, Color::rgb(1, 2, 3)))
    );
    assert_ne!(
        base,
        text_key(&text("hello!", 0.0, 20.0, Color::rgb(255, 255, 255)))
    );
    assert_ne!(
        base,
        text_key(&text("hello", 0.0, 24.0, Color::rgb(255, 255, 255)))
    );
}

/// One synthetic "frame": thousands of distinct candidate lines, like the
/// word-wrap loops of a long transcript. The same frame measured again must be
/// served from the cache, otherwise every redraw re-shapes the whole transcript.
fn synthetic_frame(distinct: usize) -> Vec<String> {
    (0..distinct)
        .map(|i| format!("candidate line {i} of the transcript wrap loop"))
        .collect()
}

/// Prints before/after numbers for a ~27k-key frame (the size of a 200-message
/// transcript commit): `cargo test -p lumen-render measure_cache_bench -- --ignored --nocapture`.
#[test]
#[ignore = "manual benchmark"]
fn measure_cache_bench() {
    use crate::text::{measure_stats, reset_measure_stats};
    let _guard = crate::tests::MEASURE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let frame = synthetic_frame(27_000);
    for line in &frame {
        let _ = measure_text(line, 13.0, false, false);
    }
    reset_measure_stats();
    let started = std::time::Instant::now();
    for line in &frame {
        let _ = measure_text(line, 13.0, false, false);
    }
    println!(
        "second identical frame: {:?} {:?}",
        started.elapsed(),
        measure_stats()
    );
}

/// The previous implementation (a fresh candidate `String` per probe), kept as the
/// reference the buffer-reusing search must equal.
fn ellipsize_reference(text: &str, size: f32, mono: bool, bold: bool, max_width: f32) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    if !max_width.is_finite() || max_width <= 0.0 {
        return String::new();
    }
    if measure_text(text, size, mono, bold) <= max_width {
        return text.to_owned();
    }
    let ends: Vec<usize> = text
        .grapheme_indices(true)
        .map(|(start, grapheme)| start + grapheme.len())
        .collect();
    let fits = |count: usize| {
        let end = if count == 0 { 0 } else { ends[count - 1] };
        let candidate = format!("{}…", &text[..end]);
        measure_text(&candidate, size, mono, bold) <= max_width
    };
    if !fits(0) {
        return String::new();
    }
    let (mut lo, mut hi) = (0usize, ends.len());
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let end = if lo == 0 { 0 } else { ends[lo - 1] };
    format!("{}…", &text[..end])
}

#[test]
fn ellipsize_with_a_reused_buffer_equals_the_reference_search() {
    let cases = [
        "A fairly long transcript line that has to be shortened",
        "한국어 문장은 폭이 넓어서 잘리는 위치가 다릅니다 👨‍👩‍👧‍👦 🇰🇷 e\u{301}",
        "mixed العربية and עברית and 日本語のテキスト",
        "i",
        "",
        "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWW",
    ];
    for text in cases {
        for max in [0.5, 6.0, 14.0, 40.0, 97.5, 240.0, 5_000.0] {
            for (size, mono, bold) in [
                (13.0, false, false),
                (11.0, true, false),
                (15.0, false, true),
            ] {
                assert_eq!(
                    ellipsize_to_width(text, size, mono, bold, max),
                    ellipsize_reference(text, size, mono, bold, max),
                    "{text:?} at {max}px, size {size}"
                );
            }
        }
    }
}
