#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use crate::text::{
    ellipsize_to_width, measure_text, measure_text_in_family, measure_text_weight, safe_font_size,
    text_key,
};
use lumen_ui::Rect;
use lumen_ui::{Color, FontWeight, TextPrimitive};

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
fn measure_text_is_finite_for_cjk_emoji_rtl() {
    for text in [
        "日本語のテキスト",
        "😀😀😀",
        "👨\u{200d}👩\u{200d}👧",
        "שלום עולם",
        "مرحبا بالعالم",
        "e\u{301}",
    ] {
        let w = measure_text(text, 14.0, false, false);
        assert!(w.is_finite() && w > 0.0, "{text:?}: {w}");
    }
    // Mixed-script text is at least as wide as its widest part.
    let mixed = measure_text("abc日本", 14.0, false, false);
    assert!(mixed >= measure_text("日本", 14.0, false, false));
    // Newline-separated text reports the widest line, not the sum.
    let two = measure_text("abcdef\nab", 14.0, false, false);
    let one = measure_text("abcdef", 14.0, false, false);
    assert!((two - one).abs() < 0.5, "{two} vs {one}");
}

#[test]
fn ellipsize_cuts_on_grapheme_boundaries() {
    use unicode_segmentation::UnicodeSegmentation;
    let cases = [
        "plain ascii text that is long enough",
        "👨\u{200d}👩\u{200d}👧 family 👨\u{200d}👩\u{200d}👧 emoji run 🇰🇷🇺🇸",
        "e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}",
        "한국어 텍스트가 매우 길게 이어집니다",
    ];
    for text in cases {
        let full = measure_text(text, 14.0, false, false);
        for step in 0..24 {
            let max = full * step as f32 / 20.0;
            let out = ellipsize_to_width(text, 14.0, false, false, max);
            if out.is_empty() {
                continue;
            }
            if max >= full {
                assert_eq!(out, text);
                continue;
            }
            assert!(out.ends_with('…'), "{out:?}");
            assert!(
                measure_text(&out, 14.0, false, false) <= max + 0.01,
                "{out:?} > {max}"
            );
            let prefix = &out[..out.len() - '…'.len_utf8()];
            assert!(text.starts_with(prefix));
            let boundaries: Vec<usize> = text
                .grapheme_indices(true)
                .map(|(i, _)| i)
                .chain([text.len()])
                .collect();
            assert!(
                boundaries.contains(&prefix.len()),
                "split cluster in {out:?}"
            );
        }
    }
    assert_eq!(ellipsize_to_width("abc", 14.0, false, false, f32::NAN), "");
    assert_eq!(ellipsize_to_width("abc", 14.0, false, false, 0.0), "");
    assert_eq!(ellipsize_to_width("", 14.0, false, false, 50.0), "");
}

#[test]
fn invalid_font_sizes_are_sanitized_for_measurement() {
    assert_eq!(safe_font_size(14.0), 14.0);
    assert_eq!(safe_font_size(0.0), 1.0);
    assert_eq!(safe_font_size(-3.0), 1.0);
    assert_eq!(safe_font_size(f32::NAN), 1.0);
    assert_eq!(safe_font_size(f32::INFINITY), 1.0);
    let width = measure_text("hello", f32::NAN, false, false);
    assert!(width.is_finite() && width > 0.0);
}

#[test]
fn measure_text_handles_multiline_and_weights() {
    let wide = measure_text("WWWW", 14.0, false, false);
    assert!(wide.is_finite() && wide > 0.0);
    let multiline = measure_text("short\nsmall\ntiny\nWWWW\nmore\nlines", 14.0, false, false);
    assert!((multiline - wide).abs() < 0.05, "{multiline} vs {wide}");
    let bold = measure_text_weight("WWWW", 14.0, false, FontWeight::Bold);
    assert!(
        (bold - wide).abs() > 0.01,
        "bold {bold} should differ from regular {wide}"
    );
    assert_eq!(
        bold.to_bits(),
        measure_text("WWWW", 14.0, false, true).to_bits()
    );
}

#[test]
fn medium_and_semibold_select_their_own_faces() {
    let width = |weight| measure_text_weight("General settings", 14.0, false, weight);
    let (regular, medium, semi, bold) = (
        width(FontWeight::Regular),
        width(FontWeight::Medium),
        width(FontWeight::SemiBold),
        width(FontWeight::Bold),
    );
    assert!(
        regular < medium && medium < semi && semi < bold,
        "{regular} {medium} {semi} {bold}"
    );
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

#[test]
fn measure_cache_survives_a_repeated_large_frame() {
    use crate::text::{measure_stats, reset_measure_stats};
    let _guard = crate::tests::MEASURE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let frame = synthetic_frame(6_000);
    for line in &frame {
        let _ = measure_text(line, 13.0, false, false);
    }
    reset_measure_stats();
    for line in &frame {
        let _ = measure_text(line, 13.0, false, false);
    }
    let stats = measure_stats();
    assert_eq!(stats.calls, frame.len() as u64);
    assert_eq!(stats.misses, 0, "repeated frame re-shaped: {stats:?}");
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

#[test]
fn measure_cache_exposes_shared_stats_and_honours_invalidation() {
    use crate::text::{measure_stats, reset_measure_stats};
    let _guard = crate::tests::MEASURE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let line = "shared cache stats probe";
    let _ = measure_text(line, 13.0, false, false);
    reset_measure_stats();
    let _ = measure_text(line, 13.0, false, false);
    let stats = measure_stats();
    assert_eq!(stats.calls, 1);
    assert_eq!(stats.misses, 0, "layout and render share one entry");
    let (hits, misses, entries) = crate::TextMeasureCache::stats();
    assert_eq!((hits, misses), (1, 0));
    assert!(entries >= 1);
    crate::TextMeasureCache::clear();
    crate::TextMeasureCache::reset_stats();
    let _ = measure_text(line, 13.0, false, false);
    assert_eq!(measure_stats().misses, 1, "clearing drops the entries");
    lumen_input::invalidate_text_measure();
    reset_measure_stats();
    let _ = measure_text(line, 13.0, false, false);
    assert_eq!(measure_stats().misses, 1, "font epoch drops the entries");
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

#[test]
fn named_families_measure_distinctly_and_unknown_names_fall_back_to_mono() {
    let default = measure_text("wide test text", 14.0, true, false);
    let fallback =
        measure_text_in_family("wide test text", 14.0, true, false, "No Such Lumen Face");
    assert_eq!(
        fallback, default,
        "unknown families use the built-in mono face"
    );
    let empty = measure_text_in_family("wide test text", 14.0, true, false, "");
    assert_eq!(empty, default);
    // Two bundled families exist on every platform and have different advances.
    let geist = measure_text_in_family("wide test text", 14.0, true, false, "Geist");
    let jetbrains = measure_text_in_family("wide test text", 14.0, true, false, "JetBrains Mono");
    assert!(geist.is_finite() && jetbrains.is_finite());
    assert_ne!(
        geist, jetbrains,
        "the family is part of the measurement cache key"
    );
    // Repeating a family reuses its cached entry.
    assert_eq!(
        measure_text_in_family("wide test text", 14.0, true, false, "Geist"),
        geist
    );
}
