# Benchmarks and size budget

## Run

```sh
cargo bench -p lumen-editor -p lumen-core -p lumen-ui --bench hot_paths
cargo bench -p lumen-editor --bench hot_paths -- fold   # only the cases whose name has "fold"
cargo bench -p lumen-render --bench hot_paths
cargo test --release -p lumen perf_budget -- --ignored --test-threads=1 --nocapture
cargo test --release -p lumen-provider perf_stream -- --ignored --nocapture
cargo test --release -p lumen-provider perf_snapshot -- --ignored --nocapture
```

Each bench case runs for about one second and prints the median, 95th percentile and minimum of one
call. Compare two runs on the same idle machine; numbers from different machines do not compare.
Whole frames of the real window, stage by stage, are in [performance.md](performance.md).
The hot paths have no performance gate, because shared CI runners are too noisy. Whole-app frames
(transcript, context usage, ticks, saves) need `lumen-state`, so they are the ignored `perf_budget`
tests, which have generous limits.

## Numbers

Apple M3 Pro, macOS, with other builds running.

| Case | What it measures | Median |
| --- | --- | --- |
| `editor/type_and_erase_20k_lines` | Insert and delete one character in the middle of a 20,000-line buffer | 4.1 us |
| `fold/first_scan_20k_lines` | Fold ranges of a 20,000-line file, cold | 1.74 ms |
| `fold/keystroke_20k_lines` | Fold ranges after one line changed | 150 us |
| `composer/keystroke_80kb_context` | Type into a composer holding 80 KB, wrap it, undo | 280 us |
| `render/unchanged_frame_400_texts` | Render a frame of 400 texts that did not change | 203 us |
| `render/moved_frame_400_texts` | Render a frame of 400 texts that moved | 541 us |
| `ui/frame_list_1k_rows` | View, layout and scene of 1,000 rows | 0.93 ms |
| `ui/frame_list_10k_rows` | The same with 10,000 rows | 24.7 ms |
| `ui/frame_nested_200_cards` | View, layout and scene of 200 nested cards | 4.1 ms |
| `markdown/stream_frame_80kb` | Parse and flatten an 80 KB streaming reply | 1.40 ms |
| `markdown/plain_prose_80kb` | Parse 80 KB of plain prose | 0.24 ms |
| `markdown/unmatched_closers_16kb` | Parse 16 KB of unmatched closing delimiters | 0.28 ms |
| Terminal redraw | 80x240 redraw with a minimum contrast | 1.4 ms |
| Terminal flood, fast client | Throughput | 57 to 73 MB/s |
| Terminal flood, 10 MB/s client | Memory growth in 5 s | 21 MB |
| `perf_stream`, Anthropic Messages | Read and parse 20,000 text deltas from a loopback server | 14.9 ms |
| `perf_stream`, OpenAI-compatible | The same with OpenAI-compatible chunks | 11.0 ms |
| `perf_snapshot`, first command | Time the workspace snapshot adds to a command, 20,000 files | 218 to 258 ms |
| `perf_snapshot`, later commands | The same after the first command | 108 to 124 ms |
| `symbol_map`, first call | Rank symbols in a repository of about 2,480 source files | 286 ms |
| `symbol_map`, repeat call | The same, reading only changed files | 121 to 137 ms |

## Nightly trend

`perf-macos` appends each run's budget values to `history.jsonl` (artifact `perf-trend`, last 180 runs) and prints the last 14 in the run summary. The same nightly workflow reports line coverage and runs one of 28 slices of the mutation tests.

## Binary size

`scripts/ci/size_budget.sh` is a nightly alarm, not a gate. The `perf-macos` job of `extended.yml`
fails when the macOS arm64 release build is more than 10% over the recorded size. No pull request is
blocked by it.

| `target/release/lumen`, macOS arm64 | Bytes |
| --- | --- |
| Recorded baseline, 2027-01-01 | 105,003,520 |
| Budget (baseline + 10%) | 115,503,872 |

The baseline before was 90,530,672 (2026-12-30), with a budget of 99,583,739. `main` had grown to 97,504,000 when SVG files and PDF pages began to be drawn without outside programs, which adds about 7.5 MB:

| Part | Size |
| --- | --- |
| Code and constants | 6.4 MB |
| Symbol names | 1.0 MB |
| The helper process that decodes them | 0.08 MB |

- SVG is about 2.7 MB: `usvg`, `resvg`, and a second text shaper (`harfrust` 0.16 with `read-fonts`, beside the 0.5 that the interface uses).
- PDF is about 4.7 MB: mostly the `hayro` crates (parser, fonts, interpreter, image decoders, character maps), then `vello_cpu`, `pic_scale` and `brotli`.
- Left in on purpose: pictures inside SVG files (0.44 MB), the standard PDF fonts (0.26 MB) and the character maps for Chinese, Japanese and Korean (0.48 MB). Without them documents lose content.

Follow-up: bring `harfrust` to one version. That removes the duplicate shaper. It changes `Cargo.lock` to versions that have to be fetched from the network, and `cosmic-text` and `usvg` have to agree on one.

To raise it, set `BASE_BYTES` in the script to the measured size and say in the commit what grew.
