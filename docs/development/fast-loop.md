# Fast loop

Two tiers. Work with the local loop; let CI be the full run.

## Local: only the crates you touched

```sh
scripts/dev/quick.sh                  # against origin/main
scripts/dev/quick.sh 'test(/dialog/)' # the same, with a nextest filter
```

It runs, and stops at the first failure: `cargo fmt --all --check`, `cargo check` and clippy for the crates with a changed file, their tests under nextest, and `scripts/ci/preflight.sh fmt guards`. It prints the time of each stage. It never builds `--workspace`, so it does not test the crates that depend on yours, or `lumen` for a change in a lower crate. CI does.

`BASE=other-branch` compares with another branch. A change to `Cargo.toml`, `Cargo.lock`, `assets/` or `.cargo/` belongs to no crate: CI covers it.

## Pictures of scenes

```sh
git fetch origin main
scripts/dev/shots.sh render -t light -l ko -s 700x640 /tmp/after settings home
scripts/dev/shots.sh pairs /tmp/before /tmp/after /tmp/pairs
```

Render `before` from a checkout of `main` (or point `LUMEN_BIN` at a build of it). Scene names are in `crates/lumen-state/src/scenes/`. The other scripts are for other jobs: `screenshots.sh` takes the fixed English set of the documentation, `capture.sh` a fixed list of names and sizes, and `regression_gate.sh` compares hashes of all scenes.

## CI: the full run

Push and read the result.

```sh
gh pr checks PR --watch --interval 30
gh run view RUN --log-failed     # the log of the failed jobs
gh run rerun RUN --failed        # repeats one slice; nothing compiles again
```

The summary of a `report` job names each failed test, its place and a command that repeats it. The `macos` jobs are not required: read their failures, and they do not block the merge.

## A flaky test that is not yours

CI repeats a failed test once and lists a flaky one by itself ([testing.md](testing.md#flaky-tests)). If a test fails in your local run and has nothing to do with your change, run it once more alone. If it passes, write one line in `.local/flaky.md` (test, date, branch, first line of the failure) and go on.
