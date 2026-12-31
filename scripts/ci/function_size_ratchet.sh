#!/usr/bin/env bash
# Function-size ratchet: no function over the limit may grow, and no new one may cross it.
#
#   scripts/ci/function_size_ratchet.sh            fail when a function grew past its baseline
#   scripts/ci/function_size_ratchet.sh --record   rewrite the baseline
#
# A function is counted from its `fn` line to its closing brace. Test files and inline
# `#[cfg(test)] mod … { }` blocks are left out. The baseline
# (scripts/ci/function_size_baseline.txt) holds "<count> <file> <name>" for every function over the
# limit. A function that shrank passes; record it so that it cannot grow back.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
BASELINE="scripts/ci/function_size_baseline.txt"
LIMIT=150

# Pure data tables only, one "<file> <name>" entry each with its reason: their length follows the
# number of entries, so splitting them buys nothing.
exempt_functions() {
  cat <<'TABLES'
# The keyword list of each language the highlighter knows.
apps/lumen/src/view/chat/code/languages.rs keywords_for
# One icon per menu action.
apps/lumen/src/view/menu_icons.rs glyph
# JSON schemas of the tools offered to a model, one literal per tool.
crates/provider/src/native/defs.rs native_tool_definitions
crates/provider/src/native/agent_tools.rs definitions
crates/lumen-orchestration/src/mcp.rs tool_definitions
TABLES
}

sources() {
  git ls-files --cached --others --exclude-standard -- '*.rs' | LC_ALL=C sort -u |
    while IFS= read -r file; do
      case "$file" in */tests/* | */benches/* | */tests.rs | *_tests.rs) continue ;; esac
      if [ -f "$file" ]; then
        printf '%s\n' "$file"
      fi
    done
}

# "<count> <file> <name>" for every function over the limit. rustfmt closes a block with a `}` at
# the indentation of the line that opened it, which is how a body's end is found.
current() {
  sources | tr '\n' '\0' | xargs -0 awk -v limit="$LIMIT" '
    FNR == 1 { depth = 0; skipping = 0; pending = 0 }
    skipping { if ($0 == "}") skipping = 0; next }
    /^#\[cfg\((all\()?test[,)]/ { pending = 1; next }
    pending && /^(#\[|\/\/)/ { next }
    pending && /^(pub(\([^)]*\))? )?mod [a-z_0-9]+ \{$/ { pending = 0; skipping = 1; next }
    { pending = 0 }
    depth && !opened[depth] {
      if ($0 ~ /\{$/) opened[depth] = 1
      else if ($0 ~ /;$/ && $0 ~ ("^" indent[depth] "[^ ]")) depth--
    }
    depth && ($0 == indent[depth] "}") {
      count = FNR - start[depth] + 1
      if (count > limit) print count, FILENAME, name[depth]
      depth--
      next
    }
    /^ *(pub(\([^)]*\))? )?(default )?(const )?(async )?(unsafe )?(extern "[^"]*" )?fn [A-Za-z_]/ {
      if ($0 ~ /[;}]$/) next
      depth++
      match($0, /^ */); indent[depth] = substr($0, 1, RLENGTH)
      match($0, /fn [A-Za-z_0-9]+/); name[depth] = substr($0, RSTART + 3, RLENGTH - 3)
      start[depth] = FNR
      opened[depth] = ($0 ~ /\{$/)
    }
  ' | EXEMPT="$(exempt_functions)" awk '
    BEGIN { n = split(ENVIRON["EXEMPT"], rows, "\n"); for (i = 1; i <= n; i++) { if (rows[i] ~ /^#/) continue; split(rows[i], f, " "); skip[f[1] " " f[2]] = 1 } }
    !(($2 " " $3) in skip)
  ' | LC_ALL=C sort -k2,2 -k3,3 -k1,1nr
}

now="$(current)"

if [ "${1:-}" = "--record" ]; then
  printf '%s\n' "$now" >"$BASELINE"
  echo "function_size_ratchet: baseline rewritten"
  exit 0
fi
[ -f "$BASELINE" ] || {
  echo "function_size_ratchet: missing $BASELINE (run with --record)" >&2
  exit 2
}
# Functions of one name in one file are matched longest first.
printf '%s\n' "$now" | awk -v limit="$LIMIT" '
  NR == FNR { if (NF) allowed[$2 " " $3, ++had[$2 " " $3]] = $1; next }
  !NF { next }
  {
    key = $2 " " $3; i = ++seen[key]
    if (!((key, i) in allowed)) {
      printf "function_size_ratchet: FAIL: %s: fn %s has %s lines; a new function may not exceed %s\n", $2, $3, $1, limit
      failed = 1
    } else if ($1 > allowed[key, i] + 0) {
      printf "function_size_ratchet: FAIL: %s: fn %s grew to %s lines, baseline %s\n", $2, $3, $1, allowed[key, i]
      failed = 1
    }
  }
  END { exit failed }
' "$BASELINE" - >&2 || {
  echo "function_size_ratchet: split the function by what its parts do, then re-run" >&2
  exit 1
}
echo "function_size_ratchet: ok"
