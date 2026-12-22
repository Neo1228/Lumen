# Performance

All numbers are release builds unless marked debug. They were measured on an 11-core macOS machine (load varies) at the recorded tree. Update them together with profiling or benchmark changes.

## Frames and rendering

| Item | Before | After |
| --- | --- | --- |
| Dirty frame, 200-message session | 13 ms (438 ms before the measure-cache fix) | 0.19 ms (virtualized transcript + height memo) |
| 1,000 messages | 30 ms | 0.18 ms |
| Measure cache, 27k-key frame | 27,000/27,000 misses | 0 misses |
| Pointer move over one target | 1 view rebuild per move | 0 (`on_pointer_move_changed`) |
| `file_rows()`, 5,100 rows | 621 us | 1.9 us |
| Quick Open rank per keystroke, 4,000 paths | 1.1–1.6 ms | 0.18–0.65 ms |
| Rounded-clip text frame allocations | 660 | 55 |
| `hello --snap` | 70 ms | 50 ms |
| 100k-node scene `Runtime::new` / dirty frame | 36 / 52 ms | unchanged (layout dominates) |
| 200 `hit_at` over 50k rows | 25.9 ms | 10.4–17.4 ms |
| 200 pointer moves over 50k rows | 48–52 ms | 21 ms |
| Text measure miss | 22.8–27.4 us | 17.3–22.8 us (hit 0.13 us) |
| `El`/`HitTarget` `build_scene` allocations (20k targets) | 20,042 | 5,042 (`Arc<str>` keys/roles/labels) |
| `scaled_into` allocations | 15,000 | 0 |
| `Runtime::commit` allocations, 10k nodes | 60,030 | 50,014 |
| Caret blink view builds/s | 2.0 | 0.2 (paint-only `El::blink`) |
| `frame()` per wake (48 / 600 messages) | 0.54 / 0.80 ms | 0.11 / 0.14 ms |

## Chat and transcript

| Item | Before | After |
| --- | --- | --- |
| 600-message chat cold first frame | 1,154 ms | 3.6 ms (viewport ± margin measured, rest estimated) |
| Width-change frame | 1,160 ms | 0.9 ms |
| Per-message height model mean absolute error | 31–57% | 0.7–2.0% |
| Max prefix drift | 43% | 0.6% of total |
| First wheel-up jump from bottom | 125 px | removed |
| Idle wakeups in 10 s (chat / settings) | 55 / 55 | 22 / 16 |
| Code-wrap toggle reflected in chat estimate | no | yes |

## Editor and viewer

| Item | Before | After |
| --- | --- | --- |
| 5k-line (275 KB) editor keystroke p50 | 1.23 ms | 0.39 ms (key + marks + content 1.27 → 0.48 ms) |
| Viewer edit-mode per-frame full buffer copy | copied every frame | removed |
| Undo history | 200 steps, unbounded bytes (512 KB file ≈ 200 MB) | 8 MiB byte budget, newest step always kept, `VecDeque` |
| 2 MB buffer keystroke (line/wrap index) | 4–43 ms depending on position | about 5.5 ms at start and end |
| 20k-line viewer at line 15,000 | 1,200-line cap | 30–200 visible rows, cached frame under 50 ms |
| Markdown preview 20k lines (debug) | not virtualized | cached frame 0.46 ms |
| `TextField::insert` without a limit | counted every grapheme per key | counts only when a limit can be exceeded |
| 200-line composer keystroke p50 | — | 100 us |
| Geometry + paint per frame p50 | — | 122 us |
| Selection drag over 1,000 messages, pointer move | — | 41 ns |
| Report + paint of 60 visible lines | — | 1.2 us |
| Select all, 1,000 messages | — | 8 us |
| Copy 1,000 messages (317 KB) | — | 2.3 ms |
| Layout cache opportunity | layout runs twice per frame | about 60 us save possible, not adopted |

## Storage and cold transcripts

| Item | Before | After |
| --- | --- | --- |
| Save log bytes per 20 turns (5.4 MB store) | 108 MB | 5.6 MB (delta log, per-session cache, 400 ms debounce) |
| Small-store `save_now` | first 2 ms, steady 4 ms, max 13 ms | about the same |
| 50,000 × 400 B session resident memory | 59,136,385 B | 139 B |
| Same session RSS | 126,624 KiB | 76,672 KiB |
| 50k × 400 B load peak RSS | 65.1 MiB | 41.2 MiB (stream parse above 8 MiB) |
| 50k × 400 B save peak RSS | 123.3 MiB | 73.5 MiB |
| Cold spill write (no fsync) | 46 ms | 4.4 ms |
| Store parse 7.4 MB / 60 sessions | 28 ms | 7.7 ms (chunk scanner + parallel `from_slice`) |
| 24.4 MiB single session parse | 76 ms | 31–38 ms (peak RSS about 64 MiB vs 36 MiB streamed) |
| 100 MiB session parse | 333 ms | 81 ms (batched on up to 8 threads; peak RSS 147 MiB = 1.46× file) |
| One-message save at 50k messages | 107.9 ms | 15.1 ms median (journal delta, 0 snapshot bytes; full compaction 107.8 ms) |

## Startup and fonts

| Item | Before | After |
| --- | --- | --- |
| Release font scan + 4 weights (`font_start_bench`) | 172 / 182 / 178 ms | 43.4 / 44.7 / 42.7 ms (8-thread mapping cut 117 → 14 ms) |
| `hello --snap --scale 2` (debug, 1 weight) | 272 ms | 111–146 ms |
| `lumen --scene home --snap --scale 2` (debug, 4 weights) | 724 / 902 / 807 ms | 230 ms warm local (debug) before the idle/launch work, 200 ms after; CI perf budgets cover startup/snap regression |
| `lumen --scene home --tree` (debug, warm) | 150 ms | 120 ms (cards and periodic loops no longer rebuild every tick) |
| `lumen serve` idle CPU | 0.4% local debug (`scripts/ci/perf_budget.py`, budget <= 5%, measured as a 10 s `/proc` CPU delta on Linux) | unchanged, now measured alongside startup/large-repo budgets |
| Terminal blink with capture / unfocused / hidden | woke every 500 ms | paused while capture, unfocused or hidden; resumes on focus, hover, search or output |
| Full pixel gate wall time (344 scenes, 4 parallel workers) | — | about 12 s |
| `lumen status` (release) | 13–14 ms | about the same |

## Accessibility and icons

| Item | Before | After |
| --- | --- | --- |
| Accessibility signature, 5,000 hits | 24.7 ms | 0.50 ms |
| Accessibility tree build, 5,000 hits | 25.1 ms | 0.66 ms |
| Signature / build, 20,000 hits | 347 / 326 ms | 2.7 / 3.2 ms |
| Invalid SVG icon | re-parsed every frame | bounded negative cache |
| Worst `prepare_text` global font-lock stall | 11–50 ms | 2–6.5 ms (per shaped text) |

## Provider and HTTP

| Item | Value |
| --- | --- |
| SSE chunk parse | about 0.95 us/chunk |
| Frame 1,000 events | 125 us |
| Request body build for 200 × 2 KB history | 29 us (+188 us serialization) |
| Typed SSE chunk parser, 100k chunks | 114 ms → 55 ms |
| Provider stream pump latency | 6–7 ms → 0.05 ms |
| Companion idle accept loop | 100 wakeups/s → blocking accept |
| `/run sleep 1`, `/git*`, forge, browser on UI thread | up to 15–30 s block → tens of us return (`spawn_task`) |

## Build and binary

| Item | Value |
| --- | --- |
| Dev dependency optimization (`opt-level = 2`) | 2x capture 3.8 s → 1–1.6 s; binary 91 MB → about 48 MB |
| Release `lto = "thin"`, `codegen-units = 1` | binary 32.8 → 25.3 MB, cold build about +6%, no runtime change |
| Fat LTO | binary 19% smaller, no runtime gain, +50 s build → rejected |
| Cold dev build of `lumen`, ssh on / off | 99.9 s / 56.6 s (`aws-lc-sys` build script 65.2 s on the critical path) |
| First-party crate build share | 2.9% of unit time |
| Incremental edit | 1.4–4.5 s (dependency-chain bound) |
| First-keystroke cold font load | 150–240 ms |
| Clean `lumen-state` test binary build | 84.9 s → 31.1 s (no winit/wgpu link) |

## Measured and reverted

| Attempt | Result |
| --- | --- |
| Lean font database | Changed CJK, Arabic, Thai, and Ethiopic fallback faces → reverted |
| Compact terminal cell text | No measurable gain → reverted |
| Hover dirty-flag plumbing | Unneeded once a dirty frame is 0.19 ms |
| `panic = "abort"` | Worker jobs rely on unwinding → forbidden |
| Fat LTO | See above |
| `strip = "symbols"` | No saving on macOS |

## Idle cost (window focused or not)

| Item | Before | After |
| --- | --- | --- |
| OS appearance probes (`defaults` / `gsettings` / `reg.exe`) | 3 child processes every 2 s, forever, on three threads | one worker thread: at start, on window focus, then every 60 s while focused; none while unfocused |
| Ports scan (`lsof`) | every 6 s while the app is open | focused window only; every 30 s after two identical scans; an explicit refresh is immediate |
| Foreground-process lookup (`ps` x2) | every 5 s on the UI thread while a terminal is visible | worker `Job`, focused window only |
| Quiet loop wake, no open source | 750 ms | 750 ms focused, 2 s unfocused |
| Focused caret with no input | blinks forever (a full-scene present every 530 ms) | solid after five cycles (5.3 s); any caret move restarts it |
| Disk-space check (`df`) | UI thread, every 30 min | worker `Job` |
| Cold-transcript spill write | UI thread | worker `Job`; messages leave memory once the file is written |
| Bot avatar and terminal thumbnail decode | UI thread, on first paint | worker (`view_jobs`); the fallback shows until it lands |
| OS preferred language | probed before the first frame | last answer read from `os-language`, refreshed on a worker |
| SSH remote actions, skills install / update / check / import | UI thread, 15 s to minutes | `spawn_task`; remote actions hold a 30 s overall deadline |

`scripts/ci/ui_thread_guard.sh` is a ratchet over `crates/lumen-state`: a file may not gain a process spawn, `.output()`, `ureq::`, `thread::sleep` or channel `.recv()` without raising `ui_thread_guard_baseline.txt` in the same change.

Open: the terminal still wakes every 200 ms while visible and quiet (the PTY reader has no event-loop wake-up to replace the poll); a hot session's chat layout still rehashes every message on a rebuild.

## Regression guards

- `scripts/regression_gate.sh`: all 344 scenes at 2x compared by PNG hash, normalized tree hash for 5 live-PTY or time-driven scenes.
- `scripts/check.sh --gate`: quality gate plus pixel gate.
- `cargo nextest` tests: allocation counters, deterministic counters, incremental-equals-rebuild checks.
- `ignored` benches: `lumen-state` `bench_*` (5k-line editor, 200-line composer, 1,000-message selection, save debounce, `save_now`), view `caret_blink_bench` and `blink_flip_host_bench`, `provider_streaming_bench`, `font_start_bench`, `lumen-core` allocation and layout oracle.
- `tools/alloc-probe` + `scripts/alloc_probe.sh`: counting allocator for frame allocations (outside the workspace because it needs `unsafe`).
- `scripts/capture.sh`: fixed-resolution capture.

Hit-target string allocations, journal fingerprinting of very large sessions, and very large session parsing remain open costs.
