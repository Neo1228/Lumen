#!/usr/bin/env bash
# UI-thread blocking-call ratchet for crates/lumen-state (the state the window thread owns).
#   scripts/ci/ui_thread_guard.sh            fail when a file gains a blocking call
#   scripts/ci/ui_thread_guard.sh --update   rewrite the baseline after a call was removed
#
# Counts, per non-test source file, the calls that block a thread: process spawns, `.output()`,
# `git_command()`, `proc` output `capture(`, `ureq::`, `thread::sleep`, channel `.recv()` and
# terminal-daemon calls. Most are already on workers; the baseline
# (scripts/ci/ui_thread_guard_baseline.txt) records today's counts so a NEW call fails CI until it
# is moved behind `State::spawn_task` / a `Job` (docs/architecture/threading.md) or, when it
# really runs off the UI thread, the baseline is raised in the same change with a reason.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
BASELINE="scripts/ci/ui_thread_guard_baseline.txt"
PATTERN='Command::new[(]|[.]output[(][)]|git_command[(][)]|(proc::|(^|[=(])[[:space:]]*)capture[(]|ureq::|thread::sleep|[.]recv[(][)]|daemon::(status|kill_session|shutdown)[(]|_persistent[(]|attach_session[(]'

# "<count> <file>" per file with a blocking call: lines before the first `#[cfg(test)]` (or
# `#[cfg(all(test, ...))]`),
# comments skipped.
# shellcheck disable=SC2016
current() {
  find crates/lumen-state/src -name '*.rs' \
    ! -path '*/tests/*' ! -name 'tests.rs' ! -name '*_tests.rs' | LC_ALL=C sort |
    PATTERN="$PATTERN" xargs awk '
      /^[[:space:]]*#\[cfg\((all\()?test[,)]/ { nextfile }
      /^[[:space:]]*\/\// { next }
      $0 ~ ENVIRON["PATTERN"] { if (!n[FILENAME]++) order[++files] = FILENAME }
      END { for (i = 1; i <= files; i++) print n[order[i]], order[i] }
    '
}

if [ "${1:-}" = "--update" ]; then
  current >"$BASELINE"
  echo "ui_thread_guard: baseline rewritten"
  exit 0
fi

[ -f "$BASELINE" ] || { echo "ui_thread_guard: missing $BASELINE (run with --update)" >&2; exit 2; }

current | awk '
  NR == FNR { allowed[$2] = $1; next }
  $1 > allowed[$2] + 0 {
    printf "ui_thread_guard: FAIL: %s has %s blocking call(s), baseline %d\n", $2, $1, allowed[$2]
    failed = 1
  }
  END { exit failed }
' "$BASELINE" - >&2 || {
  echo "ui_thread_guard: run slow work through State::spawn_task or a Job, then re-run; see docs/architecture/threading.md" >&2
  exit 1
}
echo "ui_thread_guard: ok"
