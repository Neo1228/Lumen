//! The timing loop shared by the benches of `lumen-core`, `lumen-editor` and `lumen-ui`
//! (std only; docs/development/benchmarks.md says why no harness crate).
//!
//! `cargo bench -p <crate> --bench hot_paths [-- <filter>]`, about one second per case.

use std::hint::black_box;
use std::time::{Duration, Instant};

/// Run `work` repeatedly and print the median, 95th percentile and minimum of one call.
/// Calls shorter than a sample are batched, so the clock resolution does not show.
pub fn case<R>(name: &str, mut work: impl FnMut() -> R) {
    let mut args = std::env::args().skip(1).filter(|arg| !arg.starts_with('-'));
    if args.next().is_some_and(|filter| !name.contains(&filter)) {
        return;
    }
    let budget = Duration::from_secs(1);
    // One untimed call warms caches and sizes the batch: about 1 ms per sample.
    black_box(work());
    let start = Instant::now();
    black_box(work());
    let once = start.elapsed().as_nanos().max(1);
    let batch = u32::try_from(1_000_000 / once).unwrap_or(1).max(1);
    let mut samples = Vec::new();
    let began = Instant::now();
    while samples.len() < 20 || (began.elapsed() < budget && samples.len() < 100_000) {
        let start = Instant::now();
        for _ in 0..batch {
            black_box(work());
        }
        samples.push(start.elapsed().as_secs_f64() * 1e6 / f64::from(batch));
    }
    samples.sort_by(f64::total_cmp);
    let at = |index: usize| samples.get(index).copied().unwrap_or(0.0);
    println!(
        "{name:<44} median {:>10.2} us  p95 {:>10.2} us  min {:>10.2} us  ({} x {batch})",
        at(samples.len() / 2),
        at(samples.len() * 95 / 100),
        at(0),
        samples.len(),
    );
}
