#!/usr/bin/env bash
# UI-thread blocking-call ratchet for crates/lumen-state (the state the window thread owns).
#   scripts/ci/ui_thread_guard.sh            fail when a file gains a blocking call
#   scripts/ci/ui_thread_guard.sh --update   rewrite the baseline after a call was removed
#
# Counts, per non-test source file, the calls that block a thread: process spawns, `.output()`,
# `ureq::`, `thread::sleep`, channel `.recv()` and terminal-daemon calls. Most are already on workers; the baseline
# (scripts/ci/ui_thread_guard_baseline.txt) records today's counts so a NEW call fails CI until it
# is moved behind `State::spawn_task` / a `Job` (docs/architecture/threading.md) or, when it
# really runs off the UI thread, the baseline is raised in the same change with a reason.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
BASELINE="scripts/ci/ui_thread_guard_baseline.txt"
PATTERN='Command::new[(]|[.]output[(][)]|ureq::|thread::sleep|[.]recv[(][)]|daemon::(status|kill_session|shutdown)[(]|_persistent[(]|attach_session[(]'

count_file() {
  # Lines before the first `#[cfg(test)]`, comments skipped.
  awk -v pat="$PATTERN" '
    /^[[:space:]]*#\[cfg\(test\)\]/ { exit }
    /^[[:space:]]*\/\// { next }
    $0 ~ pat { n++ }
    END { print n + 0 }
  ' "$1"
}

current() {
  find crates/lumen-state/src -name '*.rs' \
    ! -path '*/tests/*' ! -name 'tests.rs' ! -name '*_tests.rs' | LC_ALL=C sort |
    while read -r file; do
      n=$(count_file "$file")
      [ "$n" -gt 0 ] && printf '%s %s\n' "$n" "$file"
    done
}

if [ "${1:-}" = "--update" ]; then
  current >"$BASELINE"
  echo "ui_thread_guard: baseline rewritten ($(wc -l <"$BASELINE" | tr -d ' ') files)"
  exit 0
fi

[ -f "$BASELINE" ] || { echo "ui_thread_guard: missing $BASELINE (run with --update)" >&2; exit 2; }

fail=0
while read -r n file; do
  allowed=$(awk -v f="$file" '$2 == f { print $1 }' "$BASELINE")
  allowed=${allowed:-0}
  if [ "$n" -gt "$allowed" ]; then
    printf 'ui_thread_guard: FAIL: %s has %s blocking call(s), baseline %s\n' "$file" "$n" "$allowed" >&2
    fail=1
  fi
done < <(current)

if [ "$fail" -ne 0 ]; then
  echo "ui_thread_guard: run slow work through State::spawn_task or a Job, then re-run; see docs/architecture/threading.md" >&2
  exit 1
fi
echo "ui_thread_guard: ok"
