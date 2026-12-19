# Test strategy

## Running tests

```sh
# Full quality gate: format, clippy, tests, unused dependencies, licenses
scripts/check.sh

# Fast gate: format and clippy only
scripts/check.sh --quick

# Include the pixel gate
scripts/check.sh --gate

# Deny rustdoc warnings
scripts/check.sh --doc

# Flake hunt (N repetitions; a pass on retry fails the run)
scripts/check.sh --flaky 25

# One crate
cargo nextest run --offline -p lumen-state
cargo test --doc --workspace
```

`scripts/check.sh` uses the project-local toolchain and `--offline` when `.local/toolchain` exists. Adjust with `LOCKED=1`, `OFFLINE=0`, or `NEXTEST_PROFILE=ci`. If `$TMPDIR` is inside a git work tree, the script switches it to `/tmp` so git tests do not discover the surrounding repository.

## Test suite

`cargo-nextest` 0.9.131 or newer (0.9.154 recommended), `.config/nextest.toml`.

| Profile | Selected when | Settings |
| --- | --- | --- |
| `default` | Local runs | `fail-fast = false`, retries 0, `slow-timeout` 30 s × 3 (killed at 90 s, 5 s grace), `leak-timeout` 500 ms reported |
| `ci` | `$CI` set | Slow-test kill at 180 s, leak after 1 s fails, global timeout 30 min, JUnit `target/nextest/ci/junit.xml`, retries 0 with `flaky-result = "fail"` |
| `flaky-hunt` | `--flaky N`, nightly CI | Retries 3, `flaky-result = "fail"` — a test that needs a retry fails the run |

Test groups:

| Group | Limit | Members |
| --- | --- | --- |
| `pty` | 1 concurrent, 2 slots | `lumen-terminal` `terminal::tests::*` and 8 `lumen-state` tests that drive a live shell |
| `subprocess` | 4 concurrent | Modules that spawn `sleep`/`sh` children and assert kill or timeout latency (`proc`, `jobs`, hooks, automation runs, forge/browser processes, diagnostics, formatters, provider processes, remote/CLI tests) and `lumen-state` tests that wait on workers |

- Every test runs in its own process, so there are no in-process static or environment races.
- The tracked flaky retry list is empty. Fix a flaky test instead of retrying it (readiness handshake or capped condition instead of a wall-clock deadline).
- The current nextest list has 2,892 test items. Ignored items are opt-in benchmarks and real-tool tests.
- `cargo test --doc` runs separately because nextest does not run doctests.

## Deterministic golden and contract tests

| Target | Location | Method |
| --- | --- | --- |
| Store schema | `crates/lumen-state/src/tests/persist_golden.rs` | Pins `sessions.json` bytes |
| View state structure | `apps/lumen/src/view/tests/golden.rs` | Structure hash per state. `LUMEN_GOLDEN_DUMP`, `LUMEN_GOLDEN_LIST` | 
| Layout | `lumen-ui/tests/layout_oracle.rs` | 2,000 random Fixed/Grow/Auto trees compared with a copy of the previous algorithm for identical rects |
| Pixel regression | `scripts/regression_gate.sh` | All 117 scenes at 2x PNG hashes plus normalized tree hashes for 7 live-PTY or time-driven scenes; CI compares normalized tree hashes for every scene |
| Vim behaviour | `crates/lumen-editor/src/vim/tests/corpus.rs` | Text and cursor must match a 5,533-case corpus recorded from Vim 9.1 |
| Pickers and palette | `lumen-workspace/src/quick/tests.rs` | New fuzzy score compared with the previous implementation on random queries |
| Forge parsers | `lumen-integrations` | Typed parser compared with the previous parser on 3,000 payloads |

### Pixel gate

- The scene list is read from `crates/lumen-state/src/scenes.rs` (`pub const SCENES`), so every scene is covered without editing the script — currently 117.
- `split`, `nested`, and `nested-light` contain a live PTY prompt; `settings-privacy` and `light-settings-privacy` show the data directory size; `worker` and `light-worker` show elapsed seconds. Those 7 scenes compare a normalized tree hash (terminal body rows, session IDs, random tab suffixes, approval ids, temp paths, data sizes and elapsed seconds stripped). The rest compare the SHA-1 of a 1512×948 @2x PNG; the gate workspace includes the small files the viewer and editor scenes open so those buffers render deterministically.
- PNG hashes are verified locally on Apple silicon. A few +-1 channel pixels differ across GPU drivers and OS builds, so CI runs structure mode: `scripts/regression_gate.sh check-structure` renders every scene as a normalised element tree and compares the hash against `tests/pixel-gate-structure-baseline.txt`. The tree hash covers every key, label, icon and layout rect while stripping the same volatile values as the 7 live scenes above.
- Rendering runs in a parallel pool of `GATE_JOBS` workers (default 4); each render is bounded by `GATE_SCENE_TIMEOUT` seconds (default 60, via `timeout`, `gtimeout`, or perl `alarm`). A mismatching scene is retried up to `GATE_ATTEMPTS` times in total (default 3); a scene that only matches on a retry is listed as unstable.
- Mismatching scenes are copied with their rendered PNG/tree and `mismatches.txt` into `GATE_ARTIFACTS` (default `target/pixel-gate`), which the CI job uploads as an artifact.
- Record: `scripts/regression_gate.sh record [baseline]`. Check: `scripts/regression_gate.sh check [baseline]`. Both default to the committed hash baseline `tests/pixel-gate-baseline.txt`. Structure mode uses `record-structure` and `check-structure`, defaulting to `tests/pixel-gate-structure-baseline.txt`. Runs serialize on `/tmp/lumen-gate.lock` and use a fixed `/tmp/lumen-gate-ws` workspace.
- Re-record the baselines only after an intentional pixel or structure change; re-record both `tests/pixel-gate-baseline.txt` and `tests/pixel-gate-structure-baseline.txt` when a change affects both. `scripts/check.sh --gate` defaults to `tests/pixel-gate-baseline.txt`; override with `GATE_BASELINE`.

### Vim corpus

- `crates/lumen-editor/tests/vim/gen.py` records real Vim 9.1 behaviour with `vim -es` into `corpus.json`.
- About 1,000 keymap cases plus `it`/`at` tag objects, visual selections on empty last lines, and random tag soup: 5,533 cases total.
- The engine must match text and cursor on every case. Intentional differences go in `KNOWN_DIFFERENCES` with a reason; it is currently empty.
- Behaviours the corpus cannot record (macro recording, clipboard seam, and similar) are covered by `behaviour.rs`.

## Soak and leak tests

`crates/lumen-state/src/tests/soak.rs` checks long-run accumulation.

- Runs 10,000 ticks, 200 session switches, 500 file opens, 100 searches, and 100 terminal open/close cycles, then compares threads, file descriptors, child processes, and RSS.
- Result: threads 2 → 3, fds 4 → 4, children 0 → 0, RSS +608 KiB.
- Individual leak tests: PTY writer thread, file job workers, PR/search/SCM caches, launcher zombies, LSP/DAP queues and threads, provider drains and caps, companion transcript and approval caps, hooks and readers, unbounded scroll, undo, agent history, and shape caches.
- Each fix carries a test that fails before the fix.

## Fuzz-style and boundary tests

Deterministic seeded loops and adversarial inputs, with no external property-testing crate.

| Area | Checks |
| --- | --- |
| Editor | Random edits (insert, delete span, split, join) keep invariants; incremental row index equals full rebuild |
| Tabs | Multi-seed 250-step state-machine invariants |
| Policy | URL parser disagreement (`http://evil.test\@allowed.host/`), blocked path case |
| Streams | CRLF, multiline data, UTF-8 split across writes, invalid UTF-8 line, mid-stream reset, missing `[DONE]` |
| Render and UI | 100k-node scene, 100k-deep chain layout and drop, NaN/negative sizes and radii, 10k emoji/CJK/ZWJ clusters, oversized snapshot |
| Storage | Corrupt store recovery, external process merge, missing cold spill, large stream parse |
| Files and paths | Symlink, parent traversal, outside-workspace rejection; `authorized_keys` newline and duplicate boundaries |
| Time zones and words | TZif overflow, UAX #29 word and grapheme movement |

## Opt-in real-tool tests

`scripts/real-tools.sh` needs binaries outside the workspace. A missing tool prints the reason and is skipped; a group that runs must pass. Not part of the default gate.

| Group | Condition | Tests |
| --- | --- | --- |
| rust-analyzer | Working `rust-analyzer` on `PATH` | `lumen-editor` `real_rust_analyzer` ignored tests, diagnostics publishing |
| DAP (lldb-dap) | `LUMEN_DAP_BIN` executable | `lumen-state` `real_adapter` ignored tests |
| debugpy | `debugpy` module in `python3` | `lumen-state` `real_debugpy` ignored tests |
| Chrome | `LUMEN_CHROME_E2E=1` | `lumen-integrations` `real_headless_chrome_e2e` ignored tests |
| vim, less, top | All three installed | `lumen-terminal` `tests_programs` on a real PTY |

## Supporting scripts

| Script | Use |
| --- | --- |
| `scripts/alloc_probe.sh` | Frame allocation counts via the counting allocator in `tools/alloc-probe` (release) |
| `scripts/ax_check.sh` | macOS live check of the native accessibility tree through `osascript`/System Events and `scripts/axprobe.swift`: roles, names, text nodes, values, AXPress and set-value actions (opt-in, needs Accessibility permission; exits 77 without it) |
| `scripts/window_shape_check.sh` | macOS live capture check for rounded transparent window corners, opaque body, and no fringe (opt-in) |
| `scripts/verify_icons.sh` | Verify `assets/icons/*.svg` are byte-identical to a pinned lucide-static version (network) |
| `scripts/capture.sh` | Fixed-resolution 2x QA captures |
| `scripts/screenshots.sh` | Regenerates the 2x documentation screenshots in `docs/screenshots` from scenes |
| `scripts/check.sh` | Combined quality gate |

## Ignored benchmarks

| Benchmark | Location | Measures |
| --- | --- | --- |
| `bench_typing_in_a_5k_line_editor` | `lumen-state` | 5k-line editor keystroke p50 |
| `bench_typing_in_a_200_line_composer` | `lumen-state` | 200-line composer keystrokes |
| `bench_selection_drag_over_a_1000_message_transcript` | `lumen-state` | Selection drag, report, paint, select all, copy |
| `bench_save_debounce_during_a_typing_burst` | `lumen-state` | Save requests and writes inside the debounce window |
| `bench_save_now_latency` | `lumen-state` | `save_now` latency |
| `caret_blink_bench`, `blink_flip_host_bench` | `apps/lumen` | Caret blink and host cost |
| `provider_streaming_bench` | `lumen-provider` | SSE parse, framing, request body |
| `font_start_bench` | `lumen-render` | Font scan and match startup |

Run: `cargo test --release -p lumen-state bench_ -- --ignored --nocapture`.
