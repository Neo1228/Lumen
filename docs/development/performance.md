# Frame timing

How long a frame of the real window takes, stage by stage, and how long a key press takes to reach
a frame. Benches of single functions are in [benchmarks.md](benchmarks.md).

## Run

```sh
python3 scripts/perf/frames.py                       # build the release app, five runs
python3 scripts/perf/frames.py --compare latency1    # a GPU setting beside the default, in turns
python3 scripts/perf/frames.py --binary PATH --runs 3 --out DIR
```

A window opens for about 90 seconds a run. Do not cover it, type or move the pointer over it. Each
run gets an empty home directory, data directory and workspace, and a model server inside the
script, so nothing of the user is read and nothing leaves the machine. No system permission is
needed. A run above `--max-load` (8) is made again up to `--repeats` (2) times and the quietest
attempt is kept. The script writes `summary.md`, `summary.json` and the reports of each run.

The scenarios: 171 characters typed into the composer at 12 a second; a transcript of eight long
replies scrolled up and down; one paced answer of 500 pieces on a 20 ms timetable; settings opened and
closed ten times; a 30,000-line Rust file scrolled down and up.

`--set long-chat` measures a stored chat of 500 messages and `--set source-control` a
repository with 2,000 changed files. The default set also resizes the window.

Before 2027-01-03 the script's clicks and wheel turns landed at half their position on a display
at scale 2, so the scroll rows taken earlier are not comparable with later ones.

## The instrument

A developer switch: with `LUMEN_FRAME_STATS=<path>` set, the window writes `<path>.txt` and
`<path>.json` with the median, p95, p99, worst and a histogram of every stage. Unset, each hook is
one `Option` check. It can be used by hand, without the script. `LUMEN_FRAME_SCRIPT=<file>` adds
scripted input: `{"steps": [...]}` of `wait_ms`, `type`, `key`, `click`, `wheel` (`at`, `dy`,
`count`), `repeat`, `resize` (logical px), `section` and `quit`, each action with an optional `every_ms`.

| Stage | What it holds |
| --- | --- |
| `input` | Handling the input events since the previous frame |
| `update` | Tick, state sync and building the view tree |
| `view` | `Runtime::commit`: the view function and the walk over its tree (inside `update`) |
| `scene` | Motion steps, layout and scene building |
| `layout` | Placing and sizing elements, without paint list and text shaping |
| `paint_list` | Pushing the scene's primitives and hit targets |
| `shaping` | Shaping text: measure-cache misses and new renderer buffers (also inside `prepare`) |
| `layout+shaping` | `layout` plus `shaping`: the most that layout reuse could remove |
| `work` | `input` plus `total` less `acquire`: the processor's own time for one frame |
| `sync` | Hover, cursor, input method and accessibility after the scene |
| `prepare` | Scene hash and scaling, text shaping, buffers, encoding the passes |
| `acquire` | Waiting for a swapchain image |
| `submit`, `present` | `Queue::submit`, `Queue::present` |
| `total` | Start of the redraw to the return of `present` |
| `key_to_frame` | A key press to the return of `present` of the next frame drawn |

`key_to_frame` ends when `present` returns, not when the screen shows the picture: the time the
image waits in the swapchain and the display's own delay are not in it. Scripted keys enter after
the system's key event and chord lookup. To measure to the screen, film the display or run
Typometer, which needs the Accessibility and Screen Recording permissions.

## Present state

Apple M3 Pro (one GPU), macOS 27.2, release build of `4052084e` with the instrument, window of
2928x1772 px at scale 2, `Fifo`, frame latency 2. **6 runs**, load average 5 to 17 (other builds on
the machine). Milliseconds; each cell is the median over the runs of that run's figure, `worst`
the largest of all runs.

| Scenario | Stage | Samples | Median | p95 | p99 | Worst |
| --- | --- | --- | --- | --- | --- | --- |
| typing | input | 1026 | 0.03 | 0.07 | 0.10 | 1.4 |
| typing | update | 1111 | 0.54 | 0.77 | 1.43 | 3.2 |
| typing | layout | 1111 | 0.05 | 0.07 | 0.13 | 0.5 |
| typing | sync | 1111 | 0.09 | 0.13 | 0.23 | 0.7 |
| typing | prepare | 1111 | 0.37 | 0.60 | 1.04 | 2.2 |
| typing | acquire | 1111 | 0.04 | 3.60 | 3.93 | 8.3 |
| typing | submit | 1111 | 0.08 | 0.12 | 0.20 | 0.4 |
| typing | present | 1111 | 0.02 | 0.03 | 0.05 | 0.1 |
| typing | total | 1111 | 1.25 | 5.85 | 6.54 | 9.2 |
| typing | key_to_frame | 1026 | 1.30 | 1.85 | 7.00 | 29.3 |
| scroll transcript | update | 906 | 0.98 | 1.85 | 1.96 | 4.0 |
| scroll transcript | layout | 906 | 0.14 | 0.29 | 0.36 | 0.6 |
| scroll transcript | prepare | 906 | 0.60 | 1.19 | 1.37 | 2.4 |
| scroll transcript | acquire | 906 | 7.07 | 18.85 | 38.93 | 155.8 |
| scroll transcript | total | 906 | 8.31 | 21.04 | 41.86 | 157.7 |
| streaming | update | 476 | 0.12 | 0.83 | 10.47 | 23.0 |
| streaming | prepare | 476 | 0.78 | 1.21 | 1.55 | 2.7 |
| streaming | total | 476 | 8.34 | 22.45 | 29.67 | 77.1 |
| settings | update | 2868 | 0.10 | 0.73 | 0.96 | 7.1 |
| settings | layout | 2868 | 0.13 | 0.20 | 0.24 | 0.6 |
| settings | prepare | 2868 | 1.13 | 3.57 | 4.75 | 10.8 |
| settings | total | 2868 | 8.29 | 10.07 | 17.19 | 26.5 |
| settings | key_to_frame | 120 | 4.25 | 8.04 | 12.30 | 19.9 |
| scroll file | update | 2908 | 1.21 | 1.79 | 2.08 | 3.1 |
| scroll file | layout | 2908 | 0.19 | 0.37 | 0.46 | 0.7 |
| scroll file | prepare | 2908 | 1.25 | 1.79 | 2.43 | 3.5 |
| scroll file | total | 2908 | 4.71 | 16.95 | 20.85 | 45.1 |

Peak resident memory: 163 to 177 MB.

What the numbers say:

- The processor's own work (`update`, `layout`, `sync`, `prepare`) is a few milliseconds at the
  median. In continuous motion most of `total` is `acquire`, the wait for the display.
- **The transcript and streaming rows above are not what their names say.** The runner did not pick
  a model, so the app answered with the agent CLI it found on the machine (here one that was not
  logged in): the replies were error rows, and streaming varied from 50 to more than 600 presented
  frames with the CLI. The runner now picks its own server's model and sends the paced answer on a
  fixed timetable.

### Redraws that present nothing

While scrolling, many redraws ran the whole frame and presented nothing (`unchanged` in the
reports): an overlay scrollbar waiting to fade asked for the next redraw at once. It now wakes the
window when the fade starts, and a redraw that changed nothing while an effect runs waits 4 ms.
Same machine, 3 runs of each build, load average 5 to 8; medians of one run.

| Scenario | Presented before | Presented after | Unchanged before | Unchanged after |
| --- | --- | --- | --- | --- |
| typing | 197 | 174 | 207 | 198 |
| scroll transcript | 477 | 480 | 7,675 | 352 |
| streaming | 605 | 598 | 57 | 53 |
| settings | 491 | 490 | 381 | 379 |
| scroll file | 736 | 614 | 34,569 | 1,492 |

An idle window with a blinking caret used about 0.6% of one core before and after.

The scroll-file frame count depends on the run, not on the build: three later interleaved runs of
each (load 3 to 7) presented 373, 379 and 589 frames before and 376, 372 and 687 after, every one
of the 360 wheel events with a frame of its own. An event waited a median of 0.02 to 0.04 ms
(after) and 0.10 to 0.18 ms (before) for its redraw to start.

## GPU settings

Each setting is switched on by `--compare`, which reads `LUMEN_FRAME_TRY` in `window/gpu.rs` only
while the instrument is on. **All three stay at their defaults**: none was better in every round.
The rounds below were taken with a temporary build switch that changed the same values; default and
trial took turns.

### One frame queued ahead (`latency1`)

**6 rounds**, load 5 to 19. Median per run, then the median over runs.

| Scenario | Measure | Default (2) | 1 | 1 higher in |
| --- | --- | --- | --- | --- |
| typing | total | 1.25 | 1.41 | 4 of 6 |
| typing | key_to_frame | 1.30 | 1.45 | 4 of 6 |
| scroll transcript | frames presented | 159 | 109 | 1 of 6 |
| scroll transcript | total | 8.31 | 16.27 | 6 of 6 |
| settings | frames presented | 479 | 339 | 0 of 6 |
| settings | total | 8.29 | 8.51 | 6 of 6 |
| settings | key_to_frame | 4.25 | 4.26 | 3 of 6 |
| scroll file | frames presented | 482 | 368 | 1 of 6 |
| scroll file | total | 4.71 | 20.16 | 6 of 6 |

Six more rounds under load 16 to 72 went the same way: settings frames 432 to 315, scroll file
frames 439 to 313.

- Settled: with one frame queued the animation of settings shows about 30% fewer frames, and the
  wait for a swapchain image is longer.
- **Undecided, rerun on a quiet machine:** `key_to_frame`, and whether the picture reaches the
  screen sooner (the instrument cannot see that; it needs a camera or Typometer):
  `python3 scripts/perf/frames.py --compare latency1`

### Memory blocks (`memory`)

`wgpu-hal` 31 ignores the memory hint on Metal, so no difference is expected on macOS. **6 rounds**,
load 16 to 72: peak resident memory 170 MB both ways; frame times differed in both directions by up
to 2.7 times, which is the noise of these rounds. Windows and Linux were not measured.
**Undecided, rerun on a quiet machine:** `python3 scripts/perf/frames.py --compare memory`

### Adapter choice (`adapter`)

This Mac has one GPU, and both choices reported the same adapter. **6 rounds**, load 11 to 72: no
difference beyond the noise above. A laptop with two GPUs was not measured.
**Undecided, rerun on a quiet machine:** `python3 scripts/perf/frames.py --compare adapter`

## Program size

`target/release/lumen`, macOS arm64, one build of `4052084e`:

| Binary | Bytes |
| --- | --- |
| As built | 98,333,520 |
| After `strip -x` | 87,023,328 |
| After `strip` | 85,304,736 |

The instrument adds 84,336 bytes. Stripping stays off: crash reports carry backtraces that need the
symbols. The budget that guards the size is in [benchmarks.md](benchmarks.md).
