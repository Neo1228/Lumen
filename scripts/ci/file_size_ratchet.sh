#!/usr/bin/env bash
# File-size ratchet: no Rust source file over the limit may grow, and no new one may cross it.
#
#   scripts/ci/file_size_ratchet.sh            fail when a file grew past its baseline
#   scripts/ci/file_size_ratchet.sh --record   rewrite the baseline
#
# Counts are non-test lines: inline `#[cfg(test)] mod … { }` blocks are left out, and so are test
# files (`tests/`, `benches/`, `tests.rs`, `*_tests.rs`). The baseline
# (scripts/ci/file_size_baseline.txt) holds "<count> <file>" for every file over the limit. A file
# that shrank passes; record it so that it cannot grow back.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
BASELINE="scripts/ci/file_size_baseline.txt"
LIMIT=800

# Data tables: their length follows the number of entries, so splitting them buys nothing.
exempt() {
  case "$1" in
    crates/lumen-cli/src/cli/spec/surface_table.rs) return 0 ;;
    crates/lumen-i18n/src/parts/* | crates/lumen-i18n/src/lang_*.rs) return 0 ;;
    */tests/* | */benches/* | */tests.rs | *_tests.rs) return 0 ;;
  esac
  return 1
}

# Tracked and new files that exist in the tree.
sources() {
  git ls-files --cached --others --exclude-standard -- '*.rs' | LC_ALL=C sort -u |
    while IFS= read -r file; do
      if [ -f "$file" ] && ! exempt "$file"; then
        printf '%s\n' "$file"
      fi
    done
}

# "<count> <file>" for every file over the limit. rustfmt closes a top-level block with a `}` in
# the first column, which ends a skipped test module.
current() {
  # One awk for all files: starting one for each took four fifths of the time.
  sources | tr '\n' '\0' | xargs -0 awk -v limit="$LIMIT" '
    function finish() { count += held; if (count > limit) print count, file }
    FNR == 1 { finish(); file = FILENAME; count = held = pending = skipping = 0 }
    skipping { if ($0 == "}") skipping = 0; next }
    /^#\[cfg\((all\()?test[,)]/ { held++; pending = 1; next }
    pending && /^(#\[|\/\/)/ { held++; next }
    pending && /^(pub(\([a-z]+\))? )?mod [a-z_0-9]+ \{$/ { pending = 0; held = 0; skipping = 1; next }
    { count += held + 1; held = 0; pending = 0 }
    END { finish() }
  '
}

now="$(current)"

if [ "${1:-}" = "--record" ]; then
  printf '%s\n' "$now" >"$BASELINE"
  echo "file_size_ratchet: baseline rewritten"
  exit 0
fi
[ -f "$BASELINE" ] || {
  echo "file_size_ratchet: missing $BASELINE (run with --record)" >&2
  exit 2
}
printf '%s\n' "$now" | awk -v limit="$LIMIT" '
  NR == FNR { if (NF) allowed[$2] = $1; next }
  !NF { next }
  !($2 in allowed) {
    printf "file_size_ratchet: FAIL: %s has %s lines; a new file may not exceed %s\n", $2, $1, limit
    failed = 1; next
  }
  $1 > allowed[$2] + 0 {
    printf "file_size_ratchet: FAIL: %s grew to %s lines, baseline %s\n", $2, $1, allowed[$2]
    failed = 1
  }
  END { exit failed }
' "$BASELINE" - >&2 || {
  echo "file_size_ratchet: split the file by responsibility, then re-run" >&2
  exit 1
}
printf '%s\n' "$now"
echo "file_size_ratchet: ok"
