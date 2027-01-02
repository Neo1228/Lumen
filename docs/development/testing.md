# Test strategy

## Running tests

For the loop while you work, see [Fast loop](fast-loop.md).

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

`scripts/check.sh` uses the project-local toolchain and `--offline` when `.local/toolchain` exists. Adjust with `LOCKED=1` or `OFFLINE=0`. If `$TMPDIR` is inside a git work tree, the script switches it to `/tmp` so git tests do not discover the surrounding repository.

## Preflight

`scripts/ci/preflight.sh` runs the CI gates on the local machine in one command, keeps going after a failure and ends with a table of results. Run it before a push. Name steps to run only those (`scripts/ci/preflight.sh clippy windows`; `--list` prints the names). Before the long steps it runs `scripts/ci/prune_build.sh`, which drops incremental caches and older build hash folders; the test step stops when less than 30 GB are free, and the tests run under a temp root it removes afterwards. `scripts/clean_artifacts.sh` lists, and with `--apply` removes, the build folders of all worktrees that nothing uses.

| Step | Stands in for |
| --- | --- |
| `fmt`, `guards` | the `fmt` job; the documentation links, UI and retro guards |
| `portability` | a Windows test job: `scripts/ci/test_portability.py` flags test lines this branch adds that use `/bin/sh` or Unix sockets without `cfg(unix)` (`--all` judges every line, data strings included); also the checks of the CI scripts, `test_plan.py check` |
| `clippy`, `rustdoc` | the `clippy` job, warnings denied |
| `tests`, `doctests` | the test slices, unsplit, under `host_guard.sh`, and the doctests |
| `deny`, `machete` | the `deps` job; offline, `cargo deny` uses the advisory database already fetched |
| `structure` | `scripts/regression_gate.sh check-structure` (no CI job) |
| `windows` | `windows-lint`: clippy for `x86_64-pc-windows-msvc` with stand-ins for the C compiler, archiver and assembler |
| `linux` | the Linux `clippy` job for every crate that does not need ALSA or PipeWire headers |

The cross steps type-check only: nothing is linked or run, so a Windows or Linux test failure still shows first in CI. They need the target's standard library. `linux` cannot check `lumen`, `lumen-cli`, `lumen-state`, `lumen-provider`, `lumen-computer` and `lumen-bots`, whose dependencies need ALSA or PipeWire headers. The step lists what it skipped. Build output goes to `target/preflight`.

## Test suite

`cargo-nextest` 0.9.131 or newer (0.9.154 recommended), `.config/nextest.toml`.

| Profile | Selected when | Settings |
| --- | --- | --- |
| `default` | Local runs | `fail-fast = false`, retries 0, `slow-timeout` 30 s × 3 (killed at 90 s, 5 s grace), `leak-timeout` 500 ms reported |
| `ci` | `$CI` set (Linux, Windows and macOS CI) | Slow-test kill at 180 s, leak after 1 s fails, global timeout 30 min, JUnit `target/nextest/ci/junit.xml`, retries 1 with `flaky-result = "pass"` ([Flaky tests](#flaky-tests)) |
| `flaky-hunt` | `--flaky N` | Retries 3, `flaky-result = "fail"` — a test that needs a retry fails the run |

Test groups:

| Group | Limit | Members |
| --- | --- | --- |
| `pty` | 1 concurrent, 2 slots | `lumen-terminal` `terminal::tests::*` and the `lumen-state` tests that drive a live shell |
| `scm-git` | 12 concurrent, 2 slots | `lumen-state` source-control panel tests against real repositories |
| `render-heavy` | 4 concurrent | The scene determinism shards |
| `subprocess` | 4 concurrent | Modules that spawn `sleep`/`sh` children and assert kill or timeout latency (`proc`, `jobs`, hooks, automation runs, forge/browser processes, diagnostics, formatters, provider processes, remote/CLI tests) and `lumen-state` tests that wait on workers |

- Every test runs in its own process, so there are no in-process static or environment races.
- The tracked flaky retry list is empty. Fix a flaky test instead of retrying it (readiness handshake or capped condition instead of a wall-clock deadline); see [Flaky tests](#flaky-tests).
- Ignored items are opt-in timing runs and real-tool tests.
- `cargo test --doc` runs separately because nextest does not run doctests.

## Tests and the host machine

A test build takes nothing from the machine it runs on (`crates/common/src/host.rs`, on through the `test-support` feature):

- The home folder is a per-process folder under the temp directory unless `HOME` already lies in one. Child processes get the same folder.
- Installed tools that hold accounts or reach the network, devices or desktop (agent CLIs, `gh`, `ssh`, `adb`, `security`, `osascript`, …) count only when they lie in the temp directory, where tests put fakes. The login shell is never asked for its environment.
- New code that starts such a tool passes the name through `host::program`; new code that reads the home folder uses `proc::home_dir`.
- A `State` does not ask git about a folder outside the temp directory, such as the crate folder a test binary starts in, and git is not started for a folder with no `.git` in or above it. A `State` never waits for the drive either (`fs_atomic::skip_flush_for_tests`): no test can tell what a power cut would leave.
- A `State` that is only drawn is made with `State::unsaved(|| …)`: its session store, phone snapshot and draft stay in memory. The scene sweeps use it; whatever reads a state's files back needs a state that saves. `setup_cost.rs` in the state and the view tests holds the commands made and files written by one state and one drawn scene to fixed numbers.

`scripts/ci/host_guard.sh [nextest arguments]` runs the suite with an empty `HOME` and logging stand-ins first on `PATH`, and fails on any call or write. `scripts/check.sh`, the Linux and macOS CI slices run through it.

It also fails on what the run leaves behind, naming the test: a process still running (it then ends it), an entry in the test's temporary folder, a git command that writes to this checkout, or a changed file of this worktree. Each test process gets a temporary folder of its own, through a nextest target runner. `scripts/ci/host_guard.sh --strays` only reports orphaned processes of this checkout's test runs. Both need macOS or Linux.

So that nothing is left:

- Make temporary folders with `testutil::TestDir` (or `temp_dir`, `short_temp_dir`) and keep the guard in a variable for as long as the folder is used.
- A stand-in program that waits uses `testutil::sh_wait_until`, which gives up when its folder is gone or after twice `CEILING`.
- A fixture that starts agents or servers ends them when it drops.

Opt-in tests that drive the real machine need `LUMEN_TEST_REAL_HOST=1`; `scripts/real-tools.sh` sets it.

## Deterministic golden and contract tests

| Target | Location | Method |
| --- | --- | --- |
| Store schema | `crates/lumen-state/src/tests/persist_golden.rs` | Pins `sessions.json` bytes |
| UI guards | `scripts/ci/ui_guards.sh` | One command for scene fixture repo pollution, orphaned test processes of this checkout, forbidden names/links, empty root fit allow-list/new allow entries, baseline format, fit + alignment + narrow-layout + settings + token ratchet tests; `--static` runs checks only (CI clippy job) |
| Pixel regression | `scripts/regression_gate.sh` | Every scene at 2x PNG hashes plus normalized tree hashes for the 5 live-PTY or data-size scenes; verified locally, no CI job |
| Scene determinism | `apps/lumen/src/view/tests/determinism.rs` | Renders every scene twice in process (undisturbed; every background job started late with uneven ticks), in 16 shards, and requires identical painted primitives and element tree |
| Vim behaviour | `crates/lumen-editor/src/vim/tests/corpus.rs` | Text and cursor must match a 5,533-case corpus recorded from Vim 9.1 |

### Pixel gate

- The scene list is read from `crates/lumen-state/src/scenes/<area>.rs`, so every scene is covered without editing the script.
- `split`, `nested`, and `nested-light` contain a live PTY prompt; `settings-privacy` and `light-settings-privacy` show the data directory size. Those 5 scenes compare a normalized tree hash (terminal body rows, session IDs, random tab suffixes, approval ids, temp paths and data sizes stripped). The remaining scenes compare the SHA-1 of a 1512×948 @2x PNG; the gate workspace includes the small files the viewer and editor scenes open so those buffers render deterministically. Each scene renders with its own fixed home directory (`/tmp/lg-<scene>`), because several panes print that path and the width of random characters would move the pixels.
- A scene must not depend on load or the wall clock. The headless pump waits for every background job that finishes by itself (`AppSpec::settle`, `State::settle_for_snapshot`, bounded at 20 s) instead of giving up after a fixed 500 ms, so a loaded machine renders the settled state, not "Working… Reading repository". Scenes that show elapsed time or animation pin it (the worker sheet's run seconds, the dictation timer, the pet frame).
- PNG hashes are verified locally on Apple silicon. A few +-1 channel pixels differ across GPU drivers and OS builds, so `scripts/regression_gate.sh check-structure` renders every scene as a normalised element tree and compares the hash against `tests/pixel-gate-structure-baseline.txt`. The tree hash covers every key, label, icon and layout rect while stripping the same volatile values as the 5 live scenes above. CI does not run either mode: hosted macOS renders were not deterministic (scenes needed retries), so the local gate is the pixel check.
- `screenshots.sh` and `capture.sh` also render `GATE_JOBS` at a time. The gate renders in a parallel pool of `GATE_JOBS` workers (default 4); each render is bounded by 60 seconds (via `timeout` or perl `alarm`). A mismatching scene is retried up to `GATE_ATTEMPTS` times in total (default 3); a scene that only matches on a retry is listed as unstable.
- Mismatching scenes are copied with their rendered PNG/tree and `mismatches.txt` into `target/pixel-gate` for inspection.
- Scenes render with only the system folders on `PATH`, so the agent CLIs installed on a machine neither run nor change the pictures.
- Record: `scripts/regression_gate.sh record [baseline]`. Check: `scripts/regression_gate.sh check [baseline]`. Both default to the local, untracked hash baseline `tests/pixel-gate-baseline.txt` (hashes depend on the machine's GPU and fonts). Structure mode uses `record-structure` and `check-structure`, defaulting to `tests/pixel-gate-structure-baseline.txt`. A structure run works in a folder of its own with a random name, so several can run at once. Pixel runs serialize on `/tmp/lumen-gate.lock` and use a fixed `/tmp/lumen-gate-ws` workspace, because paths are on screen; `GATE_LOCK`, `GATE_WORKSPACE` and `GATE_HOME_PREFIX` move the lock, the workspace and the per-scene homes for a stress run beside another gate (pixel hashes then match only a baseline recorded under the same names).
- Re-record the baselines only after an intentional pixel or structure change; re-record both `tests/pixel-gate-baseline.txt` and `tests/pixel-gate-structure-baseline.txt` when a change affects both. `scripts/check.sh --gate` checks against `tests/pixel-gate-baseline.txt`.

### Hunting a flaky scene or test

1. Load every core (`perl -e 'while(1){}' &` once per core, or a parallel `cargo build`) and run `GATE_ATTEMPTS=1 scripts/regression_gate.sh check <baseline recorded on an idle machine>` ten times. `GATE_ATTEMPTS=1` turns off the retries that would otherwise hide a scene that only matches on its second render. Compare against a baseline recorded with the same `GATE_WORKSPACE`/`GATE_HOME_PREFIX`.
2. For a scene that differs, render it twice (`--scene NAME --snap a.png --tree a.txt`) and diff the trees: a "Working…" status, a "Scanning workspaces…" row, a second counter or a missing section means a background job or a clock reached the snapshot.
3. Reproduce without load: `cargo nextest run -p lumen -E 'test(/determinism/)'` delays every job and moves the clock.
4. Fix the cause: make the pump wait for the job, pin the value in the scene builder, or inject the clock. Never normalise it away in the gate.

### Vim corpus

- `crates/lumen-editor/tests/vim/gen.py` records real Vim 9.1 behaviour with `vim -es` into `corpus.json`.
- About 1,000 keymap cases plus `it`/`at` tag objects, visual selections on empty last lines, and random tag soup: 5,533 cases total.
- The engine must match text and cursor on every case. Intentional differences go in `KNOWN_DIFFERENCES` with a reason; it is currently empty.
- Behaviours the corpus cannot record (macro recording, clipboard seam, and similar) are covered by `behaviour.rs`.

## Fit sweeps and token ratchet

- The `fit_*` tests (`apps/lumen/src/view/tests/fit_audit.rs`, `robustness.rs`) render scenes across widths and fail on clipped or overflowing content. `LUMEN_FIT_WIDTHS=480,700,960` narrows the widths. Outside macOS they return without rendering unless `LUMEN_STRICT_FIT=1`.
- `token_guard.rs` counts raw colours, sizes and private widget copies per view file against `token_ratchet.txt`; a count may only fall. `UPDATE_TOKEN_RATCHET=1` rewrites the baseline. `TOKEN_RATCHET_STRICT=1` (set by `ui_guards.sh`) also fails when a count fell and the baseline did not.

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
| Files and paths | Symlink, parent traversal, outside-workspace rejection; `authorized_keys` permissions and unsupported options |
| Time zones and words | TZif overflow, UAX #29 word and grapheme movement |

## Opt-in real-tool tests

`scripts/real-tools.sh` needs binaries outside the workspace. A missing tool prints the reason and is skipped. Not part of the default gate.

| Group | Condition | Tests |
| --- | --- | --- |
| Chrome | `LUMEN_CHROME_E2E=1` | `lumen-companion` `phone_page_e2e` (the phone page's approval flow at a 390x844 touch viewport; `LUMEN_BROWSER` names a browser outside the usual places). The `lumen-integrations` browser tests are ignored tests behind the same variable |
| fish, PowerShell | Either installed | `lumen-terminal` `tests_integration`: shell integration on a real PTY |
| Codex | `codex` on `PATH` | `lumen-provider`: the installed app server still accepts the `untrusted` approval policy |

## Render smoke

`scripts/ci/render_smoke.sh` draws eight representative scenes with the installed fonts and checks each PNG (size, not flat, light or dark where the scene fixes the theme) and element tree (keys and roles). The approval diff and settings scenes also check the `--a11y` dump, which is the tree the app hands to the platform adapters, not what UI Automation or AT-SPI report (see `scripts/e2e/` for that). The `render-smoke` job in `extended.yml` runs it nightly and on manual dispatch on Ubuntu (Mesa lavapipe) and Windows (WARP) and uploads the PNGs and dumps.

```sh
cargo build -p lumen
bash scripts/ci/render_smoke.sh
```

## Runtime end-to-end checks

`scripts/e2e/` drives the built windowed app on each desktop platform, not the headless snapshot path. It is not part of CI: hosted-runner runs were flaky and slow, so run it locally on the platform under test.

| Step | Linux | macOS | Windows |
| --- | --- | --- | --- |
| Display | Xvfb 1920x1080 + Mesa lavapipe software Vulkan | logged-in desktop session | interactive desktop session |
| Accessibility tree | AT-SPI over a private D-Bus session (`python3-pyatspi` + `scripts/e2e/atspi_tree.py`) | AXUIElement (`scripts/e2e/macos_ax.swift`) | UI Automation (`System.Windows.Automation` in PowerShell) |
| Input | `xdotool` key/type | `CGEvent` posts from the Swift helper | `WScript.Shell.SendKeys` after focusing the window |
| Screenshot | `scrot` | `/usr/sbin/screencapture -l <window>` | `System.Drawing` `CopyFromScreen` |
| Permissions | none | `scripts/e2e/macos_tcc.sh` grants Accessibility and Screen Recording to the helper | none |

Each run starts `scripts/e2e/fake_provider.py`, a loopback OpenAI-compatible streaming server that logs requests and answers with `E2E_REPLY_OK`, and launches the binary with an isolated `LUMEN_HOME`, `LUMEN_FONTS=bundled`, `LUMEN_SEED_DATA=1` and `LUMEN_OPENGATEWAY_BASE_URL` pointing at that server. It then verifies:

1. the window titled `Lumen` and the key controls are in the platform accessibility tree with their names and roles: `rail.settings` (Settings) or `rail.more` (More, when Settings is in its menu), `composer` (Message composer), `chat.transcript` (Chat transcript), `ctrl.send` (Send);
2. the keyboard shortcut (`Cmd+,` on macOS, `Ctrl+,` elsewhere) opens Settings and exposes the `settings.title` heading (`General`);
3. Escape returns to the chat; typing fills the composer value and Return sends the message;
4. the provider log contains the typed message and the reply text appears in the transcript tree;
5. `home.png`, `settings.png` and `conversation.png` are written under `artifacts/e2e-<os>/`.

The AT-SPI (Linux) and UI Automation (Windows) adapters read a `Role::Label` node's name from its value, so the accessibility tree builder writes each static text run to both `label` and `value`; `crates/framework/src/accessibility/tests/statics.rs` covers that contract. The macOS tree exposes the same run as the accessibility value.

Local runs need a built binary (`cargo build -p lumen`) and the platform tools listed above:

```sh
scripts/e2e/run_linux.sh target/debug/lumen
scripts/e2e/run_macos.sh target/debug/lumen
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/e2e/run_windows.ps1
```

On macOS the helper needs Accessibility permission for the terminal that runs it; `scripts/e2e/macos_tcc.sh` writes the grant to the system TCC database. Set `E2E_KEEP=1` to keep the temporary data directory, logs and request log. The scripts print one `ok`/`FAIL` line per check and exit non-zero when any check fails.

## Supporting scripts

| Script | Use |
| --- | --- |
| `scripts/alloc_probe.sh` | Frame allocation counts via the counting allocator in `tools/alloc-probe` (release) |
| `scripts/ax_check.sh` | macOS live check of the native accessibility tree through `osascript`/System Events and `scripts/axprobe.swift`: roles, names, text nodes, values, AXPress and set-value actions (opt-in, needs Accessibility permission; exits 77 without it) |
| `scripts/e2e/` | Runtime end-to-end checks of the built windowed app on Linux, macOS and Windows (see above); run locally |
| `scripts/window_shape_check.sh` | macOS live capture check for rounded transparent window corners, opaque body, and no fringe (opt-in) |
| `scripts/verify_icons.sh` | Manual opt-in (not run in CI): verify `assets/icons/*.svg` are byte-identical to a pinned lucide-static version (network; caches under `$TMPDIR`) |
| `scripts/capture.sh` | Fixed-resolution 2x QA captures |
| `scripts/screenshots.sh` | Regenerates the 2x documentation screenshots in `docs/screenshots` from scenes |
| `scripts/check.sh` | Combined quality gate |

## Timing runs

Timing runs are ignored tests; run them in release with `-- --ignored --nocapture`. The app budgets are the `perf_budget` tests (see [Benchmarks and size budget](benchmarks.md)). Others: `editor_latency_on_a_large_file`, `session_position_time`, `workspace_list_view_time` and `refresh_fingerprint_time` in `lumen-state`, `measure_cache_bench` in `lumen-render`, and the `perf_stream` and `perf_snapshot` runs in `lumen-provider`.

## Checks by hand

No test covers these. Run them when the code they name changes.

**Ctrl+C stops a run on Windows** (`lumen orchestrate`, quitting):

1. In a console on Windows, set an orchestration worker that runs for several minutes.
2. Run `lumen orchestrate run` with a goal and wait until the task is running.
3. Press Ctrl+C once.
4. The command exits within about 5 s and `echo %ERRORLEVEL%` prints `130`.
5. Task Manager shows no worker process left.
6. `lumen orchestrate recover` shows the task ready with 0 attempts.

## Continuous integration

Pull requests have five required checks. Four run on Linux: `fmt`, `clippy` (with rustdoc warnings denied, `scripts/check_docs.sh` and the static guards), `deps` (`cargo machete`, `cargo deny check`) and `nextest` (the tests, plus `linux-smoke` with the doctests and a launch smoke, and `linux-threads`, plain `cargo test` of the crates that share state inside a process). The `windows` check passes when `windows-lint` (clippy), `windows-smoke` (launch smoke) and `windows-tests` pass (profile `ci-windows`, 20 minute global timeout; the `fit_*` sweeps, which can fail on macOS only, are left out). It is required too. A skipped job counts as passed only when the path filter found no code in the change. `macos-lint` (clippy on macOS) also runs on pull requests and is not required.

The `portability` step and the `fmt` job run the tests of the CI scripts themselves (`scripts/ci/*_test.py`).

A pull request runs the macOS tests in the `macos` jobs of `ci.yml` (arm64, four slices); they are not a required check. Pushes to `main` run them again, joined by the `nextest-macos` check (`.github/workflows/extended.yml`). Every night the tests of all crates run on all three systems, joined by the `nightly-tests` check; the `fit_*` sweeps run on macOS only. The other text-fit suites report their findings on macOS only. `ko_coverage` still renders every scene in Korean on every system, so a crash on Korean text fails any run; `layout_geometry` renders outside macOS only at night (English and Korean, `LUMEN_LAYOUT_REPORT`). The render smoke (Ubuntu and Windows) runs nightly and on manual dispatch; it builds on the dependency cache of the test build, which took its `cargo build` from about 450 s to 78 s on Linux and 126 s on Windows. Release budgets (startup, memory, idle CPU) run nightly on `main` and on manual dispatch with the `perf` input. Real-tool tests run on manual dispatch. Releases are built from `v*` tags (`release.yml`).

### After a run

- **What failed.** The `report` job of `tests.yml` (`scripts/ci/failure_report.py`) annotates each failed test at the line that panicked and writes a job summary with its message and one command that repeats it. A test that a retry or "Re-run failed jobs" passed is shown as flaky. A slice that failed with no failed test (host guard, leftover process, crash) is named too. The JUnit files stay 7 days, the compiled tests (`tests-SYSTEM`) 3 days.
- **Test time.** The same job prints the slowest tests and modules and fails when one test takes more than 120 s (`scripts/ci/test_time.py`). The slowest one took 80 s on hosted Windows (December 2026).
- **Red on `main` or in the nightly run.** `.github/workflows/red-main.yml` opens one issue for each workflow, or comments on the open one: the commit, the failed jobs and tests, whether the pull request had the same files and was green, and the revert command. The next run of that workflow whose tests ran and passed closes it; a run that skipped them does not. At night a cancelled or timed-out job counts as red. Nothing is reverted by itself. It starts working once it is on `main`.

### Flaky tests

- **One retry in CI.** In the `ci` profiles a failed test runs once more. If it then passes, the run stays green and the test is flaky; if it fails twice, the job fails. A local run does not retry.
- **Where to see the list.** For one run: the summary of its `report` job ("Tests that did not simply pass") names each flaky test and how often it failed, with a warning at the failing line. Over the last 30 days: the summary of the newest `ci-health` run, table "Flaky tests" (`gh run list --workflow ci-health.yml --limit 1`, then `gh run view ID --web`). It counts pushes to `main` and nightly runs, not pull requests.
- **Before the merge.** The `stress` job repeats the tests a pull request adds or changes for 90 seconds on Linux and Windows, without retries, with half of the cores kept busy (`scripts/ci/stress_changed.py`). It leaves out the long tests (`scripts/ci/test_seconds.json`), and does not find tests that a macro generates, or tests of which only a helper changed, and it repeats at most 200.
- **History.** `.github/workflows/ci-health.yml` runs once a day (`scripts/ci/ci_health.py`). It reads pushes to `main` and nightly runs only. Its job summary shows, by month, wall, compile and test time, and the tests that passed when repeated in the last 30 days. The history is the `ci-trend` artifact; after 90 days without a run it starts again.
- **Quarantine.** Fix first. A test that has to be retried for a while gets its own override in `.config/nextest.toml` with `# quarantine-owner:` and `# quarantine-until: YYYY-MM-DD` (at most 30 days ahead) above it; `scripts/ci/quarantine_check.py` in the `fmt` job fails without them and after the date. Retries for a whole profile are refused, except the one of the `ci` profile.

### Keeping CI fast

- **Documentation-only changes**, and changes to workflows that `ci.yml` does not run (the list is in `scripts/ci/changed-paths.sh`), skip the Rust jobs. A pull request is judged by its own changes since the merge base. Documents that a Rust test reads (`docs/reference/telemetry.md`, `docs/schemas/`, `docs/development/i18n-coverage.md`) count as code. Add a path there when a test starts to read it.
- **Compile once.** `.github/workflows/tests.yml` compiles the tests in one job for each system and hands a nextest archive to the slices. Before, 14 slices compiled for themselves: about 115 of the 160 to 250 machine minutes of a run (December 2026). A slice that failed for a passing reason repeats with "Re-run failed jobs" and compiles nothing.
- **Code that is compiled once for each type.** `cargo llvm-lines -p lumen-state --lib` counts what the crate hands to LLVM. A sixth of it was the channel and thread of a background job, built again for each of about 140 result types; `Job` and `spawn_task` now pass the result as `Box<dyn Any + Send>` (17% fewer lines, the library 5 to 34 s faster on the same runner, 11% fewer instructions in a local build without incremental compilation, 3% after a one-line edit with it). What is left: serde 16%, `BTreeMap` 10%, slice sorts 5%.
- **Workspace crates are compiled anew in every run**; only dependencies are cached. Carrying their build output over was tried on the runners (December 2026): without the test executables it saved nothing measurable, with them 60 to 100 s when only `lumen` had changed, and it cost time when a lower crate had. Of the last 40 merges, 4 would have gained clearly.
- **Workspace crates stay at opt-level 0.** Optimizing all of them (opt-level 1, December 2026) cost about five times the compile CPU and more than the tests could save; one small crate costs three to six times its own. Before trying again, sample the slow tests: the scene tests then spent their time in the file system, and the large gains came from fixing hot code. On the runners, level 1 for eight low crates alone took a full run from 8.8 to 11.9 minutes (compile on Windows 150 to 378 s).
- **Slices are dealt out by seconds** (medians of three runs each way, December 2026: the slowest slice 27 s shorter on Windows and 32 s on Linux, the time from the end of the build to the last slice 45 and 28 s). `scripts/ci/test_seconds.json` lists the tests of 5 s and more for each system, and `scripts/ci/slices.py` gives each slice an equal share of those seconds; nextest deals out the rest by count. The table only balances: a test that is missing in it still runs. The `report` job fails unless every selected test ran in exactly one slice. When the slices drift apart, download the `junit-*` artifacts of a few green runs, each into its own folder, and run `scripts/ci/slices.py learn FOLDER...`.
- **Slices compile nothing**, so they use the toolchain of the runner image and install the runtime libraries only (`RUNTIME_PACKAGES` in `tests.yml`). Keep the EGL packages in that list: without a graphics adapter the tests of `lumen-render` return early and pass.
- **A pull request tests what it can change.** `scripts/ci/test_plan.py` takes the diff and picks the crates that have a changed file as an input: their own files, those of the workspace crates they depend on, and what all share (lockfile, assets, test configuration). No earlier result is remembered. Pushes to `main` and nightly runs test everything.
- **A test that reads a file outside its crate** needs that file to be known as an input. `scripts/ci/test_plan.py check` (part of the `fmt` job and of `preflight.sh portability`) fails when it is not. It sees literal paths only, so do not build such a path at run time.
- **Tried and left out** (December 2026, hosted runners):
  - *Two build jobs for each system*, the crates built on `lumen-state` and all others, with two archives: the compile step fell from 217 to 175 s on Windows and from 117 to 79 s on Linux (medians of three runs each way), the whole run by 31 s, from 514 to 483 s. That is too little for twice the build jobs and archives. The parts need the features that the whole workspace gives their crates named by hand, or they test other code.
  - *rust-lld on Windows*: compiling and linking the app's tests took 17.5 to 18.6 s against 18.3 to 20.2 s with `link.exe`, about 1 s. Changing the linker also builds every dependency again once.
  - *The tests of `lumen-state` as a target of their own*, against the library built once: it would save at most the second compile of the library, 92 s of CPU on Windows and 51 s on Linux, which is 23 and 13 s on four cores. The chain that decides the end (library, then the app's tests: 195 of 199 s) does not contain that unit. It would need 370 test modules that use private items to reach them from outside.
  - *A split of `lumen-state`*: the areas with few edges are 8,000 of 205,000 lines, about 4 s of the library's 92 s.
  - *Launch smoke from the test archive*: the archive holds the test executable of `lumen`, not the app. Built beside the tests, the app would have the test hooks of 13 crates and the bundled fonts only, which is not what a user builds. The two smoke jobs end before the test build does (171 to 200 s against 231 to 351 s), so they cost 5 machine minutes and no waiting.
  - *One clippy job instead of three*: each system compiles other code (`cfg`), and none of the three is on the longest path. `preflight.sh windows` and `linux` do lint the other systems from one machine, with stub C tools, and stay a local check.
  - *A sparse checkout in the slices*: the tests of three crates walk through the sources of all others, and a checkout takes 3 to 10 s.
- **Add a slice** when the slices take longer than the compile job. Change the `slices` list in `ci.yml` or `extended.yml`; the aggregate check keeps its name. The account runs at most 40 jobs at once, 5 of them on macOS.
- **System packages** of the Linux jobs come from `.github/actions/system-packages`, which keeps the package files in the cache. A new runner image downloads them once. Release builds and CodeQL download them each time. When a cached entry does not install, the job downloads and its warning names the command that deletes the entry.
- **Caches** are written by `main` only; pull requests restore them. `.github/workflows/cache-cleanup.yml` deletes entries of closed pull requests, removed branches, older lock files and replaced copies (`scripts/ci/cache_sweep.sh`; `DRY_RUN=1` lists them), also after every run on `main`, so the live entries stay under the 10 GB repository limit.
