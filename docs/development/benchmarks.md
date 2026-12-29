# Benchmarks and size budget

## Run

```sh
cargo bench -p lumen-editor -p lumen-core -p lumen-ui --bench hot_paths
cargo bench -p lumen-editor --bench hot_paths -- fold   # only the cases whose name has "fold"
```

Each case runs for about one second and prints the median, 95th percentile and minimum of one
call. Compare two runs on the same idle machine; the numbers of different machines do not
compare. No CI job gates on time, because shared runners are too noisy.

## Numbers

Apple M3 Pro, macOS, 2026-12-29, load average about 8 (other builds running).

| Case | What one call does | Median | p95 |
| --- | --- | --- | --- |
| `editor/type_and_erase_20k_lines` | Insert and delete one character in the middle of a 20,000-line buffer | 4.1 us | 4.3 us |
| `fold/first_scan_20k_lines` | Fold ranges of a 20,000-line file, cold | 1.74 ms | 2.46 ms |
| `fold/keystroke_20k_lines` | Fold ranges after one line changed | 150 us | 251 us |
| `markdown/stream_frame_80kb` | Parse and flatten an 80 KB streaming reply | 1.06 ms | 1.14 ms |
| `composer/keystroke_80kb_context` | Type into a composer holding 80 KB, wrap it, undo | 280 us | 297 us |
| `ui/frame_list_1k_rows` | View, layout and scene of 1,000 rows | 635 us | 700 us |
| `ui/frame_list_10k_rows` | The same with 10,000 rows | 13.1 ms | 15.6 ms |

Whole-app frames (transcript, context usage, ticks, saves) need `lumen-state`, so they stay in
the ignored `perf_budget` tests, which have generous limits:

```sh
cargo test --release -p lumen perf_budget -- --ignored --test-threads=1 --nocapture
```

## Rendering, UI, markdown and terminal

Load average 8 to 14, median of 5 to 7 alternating runs.
`cargo bench -p lumen-render --bench hot_paths` times the renderer.

| Case | Before | After |
| --- | --- | --- |
| `render/unchanged_frame_400_texts` | 705 us | 203 us |
| `render/moved_frame_400_texts` | 695 us | 541 us |
| `ui/frame_list_1k_rows` | 1.65 ms | 0.93 ms |
| `ui/frame_list_10k_rows` | 28.1 ms | 24.7 ms |
| `ui/frame_nested_200_cards` | 5.4 ms | 4.1 ms |
| `markdown/stream_frame_80kb` | 1.60 ms | 1.40 ms |
| `markdown/plain_prose_80kb` | 1.37 ms | 0.24 ms |
| `markdown/unmatched_closers_16kb` | 12.9 ms | 0.28 ms |
| Terminal 80x240 redraw with a minimum contrast (one-off timing) | 4.4 ms | 1.4 ms |
| Terminal flood, fast client (one-off timing) | 21 to 49 MB/s | 57 to 73 MB/s |
| Terminal flood, 10 MB/s client, memory growth in 5 s | 78 to 332 MB | 21 MB |

## Why no benchmark crate

The benches use a 40-line std loop (`crates/lumen-core/benches/common/mod.rs`), so they add no
dependency.

- divan is small and pleasant to use, but its last release (0.1.21) is from April 2025.
- criterion is maintained (0.8.2) and adds statistics and reports these cases do not need, with a
  much larger dependency tree.
- gungraun (the new name of iai-callgrind) counts instructions, which would make a CI comparison
  stable. It needs Valgrind or Linux `perf` and a `gungraun-runner` of exactly the library's
  version. It cannot run on the arm64 Macs Lumen is developed on, and it has not been tried here.
  It is the candidate if a non-blocking Linux job is wanted.

## Provider streaming

A reply of 20,000 text deltas, read and parsed from a loopback server. Median (minimum) of nine
runs, Apple M3 Pro, release build with `LTO=off` and 16 codegen units, load average 7 to 10:

```sh
cargo test --release -p lumen-provider perf_stream -- --ignored --nocapture
```

| Reply | Before | After |
| --- | --- | --- |
| Anthropic Messages | 21.6 ms (20.4) | 14.9 ms (14.6) |
| OpenAI-compatible chunks | 12.7 ms (11.8) | 11.0 ms (10.8) |

The changes: the event reader lends its payload from one buffer instead of handing out a new
`String` for each event, and the Anthropic reader borrows each event's `delta` instead of cloning
it.

## Binary size

`scripts/ci/size_budget.sh` fails the nightly macOS release build (`extended.yml`,
`perf-macos`) when the app grows more than 10% over the recorded size. The budget is for
macOS arm64 only.

| `target/release/lumen`, macOS arm64 | Bytes |
| --- | --- |
| Before the font subset | 90,020,304 |
| Recorded baseline | 89,723,792 |
| Budget (baseline + 10%) | 98,696,171 |

To raise it, set `BASE_BYTES` in the script to the measured size and say in the commit what grew.

## Bundled Hangul font

`assets/fonts/LumenSansKR-Variable.ttf` is Pretendard 1.3.9 without PostScript glyph names and
without the glyphs of optional OpenType features: 6,739,336 to 6,426,332 bytes (4.6%). All
mapped characters (with the 11,172 Hangul syllables), the weight axis and every mapped glyph's
outline and variation data are unchanged; `uv run scripts/ci/subset_font.py` rebuilds the file
and checks this.

The saving is small because the syllables' outlines and weight deltas are about 6.2 MB of the
file. Dropping whole scripts (kana, private use, symbols) would have saved under 80 KB more.
The font is renamed because Pretendard reserves its name (`with Reserved Font Name
'Pretendard'`) and the OFL treats subsetting as modification.
