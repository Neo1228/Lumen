# Retrospective: recurring failures

Problems that came back more than once, their cause, and the guard that now catches each one. Add an entry when a failure repeats. `scripts/retro_guards.sh` holds the static guards; it needs no build and runs from `scripts/check.sh` and CI.

| Failure | Root cause | Guard | Run |
| --- | --- | --- | --- |
| Labels clipped or off-centre in narrow panes, dialogs and pills | Sizes fixed by eye at one window size and language; fonts differ between machines | Fit, alignment and narrow-layout tests with an allow-list that may not grow; bundled fonts in tests | `scripts/ci/ui_guards.sh` (`--full` adds the structure gate) |
| A switch saves its value and nothing changes | The setting was written without a consumer | Every preference needs a reader outside settings views. The `UNREAD` list is empty; keep it so | `scripts/retro_guards.sh` |
| Windows build fails on an unused import | Code used only under `cfg(unix)` was not gated | `check-windows` CI job (not required, so read its result) | `gh pr checks` |
| Scene hashes differ between machines | A scene rendered the clock, host name, `PATH` or a probe | Determinism sweep; give scenes fixed values | `scripts/retro_guards.sh --bare-host` |
| Tests time out only on hosted runners | A test assumed a locally installed program or driver | Use stubs; real-tool tests are opt-in | `scripts/real-tools.sh` |
| A test run reads the real keychain or user config | The secret store defaulted to the native backend | Test binaries use a file store; static check rejects global store and data directory in tests | `scripts/retro_guards.sh` |
| `main` stays red without anyone noticing | The `extended` workflow runs after merge | Check unpushed commits and the last run before calling work done | `scripts/retro_guards.sh --remote` |
| A background job result never appears | The job was not registered for polling | `every_job_field_and_poll_is_registered` test | `cargo nextest run -p lumen-state` |
| English status text in another language | A string literal was used as a status message | Catalog-ID test and a ratchet on the files it skips | `scripts/retro_guards.sh` |
| Disk fills with build artifacts | Nothing removed incremental caches and temporary files | Cleanup script | `scripts/clean_artifacts.sh` (`--apply`) |
