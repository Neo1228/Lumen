# Retrospective: recurring failures

Failures that came back more than once, and the guard that now catches each one. Evidence is from
`git log` and `gh run list` up to 2026-12-22.

`scripts/retro_guards.sh` holds the static guards added here. It needs no build and runs from
`scripts/check.sh` and the `clippy` job in `ci`.

## Off-centre or clipped labels

- **Symptom:** text clipped or off-centre in narrow panes, dialogs and pills. Fit sweeps failed
  in CI runs 50682384652, 50683793768, 50902118119 and 50930425862. Fixes include `4232d178`,
  `2ccd4e1d`, `e66cbe3c`, `77141c3d` and `ebbc6c5d`.
- **Root cause:** fixed widths and line heights sized by eye at one window size and language.
  Metrics also differed between the developer's fonts and the runner's.
- **Guard:** fit, alignment and narrow-layout tests with an allow-list that may not grow; tests
  run with bundled fonts (`1b0080ea`).
- **Run:** `scripts/ci/ui_guards.sh`, or `--full` to add the structure gate.

## Settings and controls with no effect

- **Symptom:** a switch saves its value and nothing changes. Fixes include `7e319ace`,
  `cc963fb0`, `447a36a4`, `2debba6d` and `81025579`.
- **Root cause:** the settings row, setter and stored field were written without the consumer.
- **Guard:** every `Prefs` field needs a reader outside settings views, i18n and tests.
  The `UNREAD` list in the script names the switches that still do nothing: `dock_unread`,
  `tour_seen`, `confirm_delete_chat`, `confirm_delete_artifact`, `confirm_force_push` and
  `telemetry_opted_in`. These are open defects, not exemptions. The list may only shrink. A read
  inside an unused accessor still counts, so review new accessors.
- **Run:** `scripts/retro_guards.sh`.

## CI-only failures

### Unix-only imports break Windows

- **Symptom:** `unused import: std::io::Write` failed `extended` on `main` in runs 50699049877,
  50905078093, 50930425862, 50944138983 and 50947853954.
- **Root cause:** an import used only by `cfg(unix)` code was not gated. Pull requests did not
  build on Windows. Fixed in `ebbc6c5d`.
- **Guard:** gate the import with the same `cfg` as its user. The `check-windows` job in `ci`
  compiles the workspace with warnings denied. It is not a required check, so read its result.
- **Run:** `gh pr checks`, or push the branch and open a pull request.

### Scenes that read the host

- **Symptom:** `scenes_are_deterministic_*` and structure hashes differ on runners. In runs
  50969054574 and 50969044874 the frames showed the runner's host name in a terminal tab and an
  emulator probe result. `ebbc6c5d` also fixed a line that appears only when a tool is missing.
- **Root cause:** a scene rendered the clock, the host name, `PATH` contents or a probe that may
  or may not have finished.
- **Guard:** the determinism sweep, plus a run with only system directories on `PATH`. Give a
  scene fixed fixture values instead of probing.
- **Run:** `scripts/retro_guards.sh --bare-host`.

### Host tools and services missing on runners

- **Symptom:** tests time out or fail only on hosted runners, for example
  `endpoint_engine_uploads_the_clip_with_the_provider_key` (60 s timeout, run 50479268204) and a
  missing software Vulkan driver in the pixel job (run 50453880018).
- **Root cause:** the test or job assumed a program or driver from the developer machine.
- **Guard:** use stubs. Tests that need real tools are opt-in through `scripts/real-tools.sh`.
- **Run:** `scripts/retro_guards.sh --bare-host` covers scene and fit tests only.

## Tests touching the real keychain or user config

- **Symptom:** a test run could probe or change the developer's credential store.
- **Root cause:** `SecretStore::open` picked the native backend unless an environment variable
  said otherwise, and nothing set it for `cargo test`.
- **Guard:** inside a test binary the store is file-only (`LUMEN_SECRET_BACKEND=native` opts in).
  The static guard rejects `secrets::global` and `lumen_data_dir()` in test files. It does not see
  production code that a test calls indirectly, so pass temp directories.
- **Run:** `cargo nextest run -p lumen-common -E 'test(harness)'` and `scripts/retro_guards.sh`.

## Failures on `main` that nobody saw

- **Symptom:** `extended` failed on consecutive pushes to `main` while pull request checks were
  green.
- **Root cause:** `extended` runs after the merge and its result was not read. Local commits that
  are not pushed have no CI result at all.
- **Guard:** fail on unpushed commits, or when the last `extended` run on `origin/main` is missing
  or not successful.
- **Run:** `scripts/retro_guards.sh --remote` before reporting a round as done (needs `gh`).

## Background jobs missing from the tick registry

- **Symptom:** a finished job's result never appears, or a headless snapshot is taken too early.
- **Root cause:** the job field or `poll_*` function was not added to the registry.
- **Guard:** `every_job_field_and_poll_is_registered` in `crates/lumen-state/src/tick/jobs.rs`.
  Add the slot in `tick/jobs_parts/<owner>.rs`.
- **Run:** `cargo nextest run -p lumen-state -E 'test(every_job_field_and_poll_is_registered)'`.

## Raw untranslated status strings

- **Symptom:** English status text in another interface language (`fe0791fa`, `9c22d61f`).
- **Root cause:** a literal passed to `StatusMessage`.
- **Guard:** `state_status_messages_use_catalog_ids`. It skips `session.rs`, `lib.rs`,
  `errors.rs` and `persist/`, so `scripts/retro_guards.sh` ratchets the literals in those files.
  The baseline records existing untranslated strings (open defects) and may only fall.
- **Run:** `cargo nextest run -p lumen-state -E 'test(state_status_messages)'` and
  `scripts/retro_guards.sh`.

## Disk growth from build artifacts

- **Symptom:** `target/` grows past 10 GB; scratch files and browser clones fill the disk.
- **Root cause:** nothing removed incremental caches or temporary files.
- **Guard:** a cleanup script, and the Chrome clone check in `ui_guards.sh` (`81025579`).
- **Run:** `scripts/clean_artifacts.sh`, then `--apply` (add `--all` to remove `target/`).
