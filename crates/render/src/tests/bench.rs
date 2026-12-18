//! `#[ignore]`d timing probes: `cargo test -p lumen-render --release render_bench -- --ignored --nocapture`.

#![allow(clippy::print_stdout, reason = "this module's job is to print")]

use std::time::Instant;

use crate::text::{measure_stats, measure_text, reset_measure_stats};

#[test]
#[ignore = "timing probe"]
fn render_bench_measure_miss() {
    let _guard = crate::tests::MEASURE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Warm the font system and the Latin face matches once.
    std::hint::black_box(measure_text("warm up", 13.0, false, false));
    reset_measure_stats();
    let words: Vec<String> = (0..20_000)
        .map(|i| format!("message number {i} with some words"))
        .collect();
    let t = Instant::now();
    for word in &words {
        std::hint::black_box(measure_text(word, 13.0, false, false));
    }
    let miss = t.elapsed();
    let stats = measure_stats();
    let t = Instant::now();
    for word in &words {
        std::hint::black_box(measure_text(word, 13.0, false, false));
    }
    let hit = t.elapsed();
    println!(
        "measure: {} misses in {miss:?} ({:?}/miss), hits {hit:?} ({:?}/hit)",
        stats.misses,
        miss / stats.misses.max(1) as u32,
        hit / words.len() as u32
    );
}

#[test]
#[ignore = "timing probe"]
fn render_bench_ellipsize() {
    let long = "A fairly long transcript line that has to be shortened to fit a narrow column of the sidebar".repeat(2);
    std::hint::black_box(crate::ellipsize_to_width(&long, 13.0, false, false, 120.0));
    let t = Instant::now();
    for _ in 0..2_000 {
        std::hint::black_box(crate::ellipsize_to_width(&long, 13.0, false, false, 120.0));
    }
    println!(
        "ellipsize_to_width (cached widths): {:?}/call",
        t.elapsed() / 2_000
    );
}
