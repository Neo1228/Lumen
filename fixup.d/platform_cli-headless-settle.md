# Headless `--snap`/`--tree` waits the full 20 s settle budget

File: `crates/lumen-state/src/tick/jobs.rs`
Change: mark the `nav` slot as not settled (`settle: false`):
`slot("nav", ..., Some(nav_pending), poll_nav, true)` -> `..., poll_nav, false)`.
Reason: `poll_nav` starts the background workspace scan (`workspaces/list.rs`, `Job::spawn(scan)`),
the ports scan and PR fetch jobs on the first tick when `nav.live` is true. In a checkout with many
worktrees the scan takes longer than the headless settle budget, so `State::settle_for_snapshot`
keeps returning `true` and `pump_ticks` sits in the 20 s loop even though the workspace scan cannot
change the rendered frame. The scan still completes through the normal tick poller.
Optionally also mark `async_io` and `workspace_info` `settle: false` (they are background scans too).

File: `crates/framework/src/headless.rs`
Change: lower `HEADLESS_SETTLE_BUDGET` from `Duration::from_secs(20)` to
`Duration::from_secs(2)` and add a short comment that the budget bounds a stuck background worker,
not normal work.
Reason: with the workspace scan slot no longer classified as settle-worthy, real settle work lands
in milliseconds; a 2 s ceiling still covers slow machines while preventing a 20 s `--snap`/`--tree`.

Regression test (in `crates/lumen-state/src/tests/platform_cli_parts.rs`, owned by PlatformCli, after
the above lands): construct `State::desktop_in(temp, None, false)`, call `state.tick()`, then
`state.settle_for_snapshot(Duration::from_secs(2))` repeatedly and assert it returns `false` within
2 s.
