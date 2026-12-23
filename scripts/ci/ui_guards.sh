#!/usr/bin/env bash
# UI parity guards: one command for the checks that caught repeated regressions.
#   scripts/ci/ui_guards.sh            static guards + targeted fit/alignment/narrow/layout tests
#   scripts/ci/ui_guards.sh --static   static guards only (fast, no cargo build; used by check.sh/CI)
#   scripts/ci/ui_guards.sh --full     static + targeted tests + structure pixel gate
# Tests use the existing build cache (no full build is triggered by the script itself).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

MODE=default
CLEAN_TEMP=0
while [ $# -gt 0 ]; do
  case "$1" in
    --static) MODE=static ;;
    --full) MODE=full ;;
    --clean-temp) CLEAN_TEMP=1 ;;
    ""|default) ;;
    *) echo "ui_guards: unknown flag: $1" >&2; exit 2 ;;
  esac
  shift
done

FAIL=0
fail() { printf 'ui_guards: FAIL: %s\n' "$*" >&2; FAIL=1; }
step() { printf '\n==> ui guards: %s\n' "$*"; }

step "scene fixture pollution"
for path in "$ROOT"/apps/lumen/scene-* "$ROOT"/scene-workspace "$ROOT"/apps/lumen/.lumen/notes; do
  if [ -e "$path" ]; then
    fail "scene fixture directory left in the repository: ${path#$ROOT/}"
  fi
done
if git status --porcelain --untracked-files=all | grep -E '(^|/)scene-[^/]+/?$' >/dev/null; then
  fail "untracked scene directory in git status"
fi

step "stray browser/test processes"
if ps -eo pid=,command= | grep -E 'remote-debugging-port|lumen-edge|fake-browser' | grep -vE 'ui_guards\.sh|grep -E' >/dev/null; then
  fail "stray browser/test process still running"
fi

step "disk hygiene (Chrome code_sign_clone)"
if [ "$(uname)" = Darwin ] && [ -d /private/var/folders ]; then
  chrome_running=0
  if pgrep -x "Google Chrome" >/dev/null 2>&1 || pgrep -x "Google Chrome Helper" >/dev/null 2>&1; then
    chrome_running=1
  fi
  while IFS= read -r tdir; do
    clone="$tdir/com.google.Chrome.code_sign_clone"
    [ -d "$clone" ] || continue
    size_kb=$(du -sk "$clone" 2>/dev/null | awk '{print $1}')
    size_kb=${size_kb:-0}
    if [ "$size_kb" -gt 2097152 ]; then
      size_h=$(du -sh "$clone" 2>/dev/null | awk '{print $1}')
      if [ "$chrome_running" = 1 ]; then
        echo "ui_guards: warning: Chrome code_sign_clone is ${size_h} while Chrome is running: $clone" >&2
      elif [ "$CLEAN_TEMP" = 1 ]; then
        rm -rf "$clone"
        echo "ui_guards: cleaned stale Chrome code_sign_clone (${size_h}): $clone"
      else
        fail "Chrome code_sign_clone is ${size_h} with no Chrome running: $clone (run with --clean-temp)"
      fi
    fi
  done < <(find /private/var/folders -maxdepth 3 -type d -name T 2>/dev/null)
fi

step "no new blocking calls in lumen-state (UI-thread ratchet)"
scripts/ci/ui_thread_guard.sh || fail "ui_thread_guard: new blocking call in crates/lumen-state"

step "forbidden names, links and ownership lint"
scripts/check_docs.sh

step "fit allow-list has no new entries (root list empty; archived entries unchanged)"
root_list="$ROOT/apps/lumen/src/view/tests/fit_allow.txt"
if [ -f "$root_list" ] && grep -Ev '^[[:space:]]*(#|$)' "$root_list" >/dev/null; then
  fail "root fit allow-list has entries: ${root_list#$ROOT/}"
fi
for list in "$ROOT"/apps/lumen/src/view/tests/fit_allow.d/*.txt "$ROOT"/apps/lumen/fit_allow.d/*.txt; do
  [ -f "$list" ] || continue
  if ! git cat-file -e "HEAD:${list#$ROOT/}" 2>/dev/null || ! git diff --quiet HEAD -- "$list"; then
    if grep -Ev '^[[:space:]]*(#|$)' "$list" >/dev/null; then
      fail "new or modified fit allow-list entries: ${list#$ROOT/}"
    fi
  fi
done

step "design tokens: no count above the ratchet baseline"
bash "$ROOT/scripts/ci/token_guard.sh" || fail "design-token ratchet (scripts/ci/token_guard.sh)"

step "pixel/structure baselines present and well-formed"
for baseline in tests/pixel-gate-baseline.txt tests/pixel-gate-structure-baseline.txt; do
  # The pixel baseline is local (machine-specific) and optional; the structure one is committed.
  if [ "$baseline" = tests/pixel-gate-baseline.txt ] && [ ! -e "$ROOT/$baseline" ]; then
    continue
  fi
  if [ ! -s "$ROOT/$baseline" ]; then
    fail "missing or empty baseline: $baseline"
    continue
  fi
  if awk 'NF && ($1 ~ /^#/ || (NF != 2 || length($2) != 40 || $2 !~ /^[0-9a-f]+$/)) { bad=1 } END { exit bad }' "$ROOT/$baseline"; then
    :
  else
    fail "malformed baseline line in $baseline"
  fi
done

if [ "$MODE" = default ] || [ "$MODE" = full ]; then
  if [ -x "$ROOT/.local/toolchain/bin/cargo" ]; then
    export PATH="$ROOT/.local/toolchain/bin:$ROOT/.local/cargo/bin:$PATH"
    export CARGO_HOME="${CARGO_HOME:-$ROOT/.local/cargo}"
    export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
    export TMPDIR="${TMPDIR:-$ROOT/.local/tmp}"
  fi
  OFFLINE=()
  [ -x "$ROOT/.local/toolchain/bin/cargo" ] && OFFLINE=(--offline)
  step "fit, alignment, narrow layout, geometry and settings tests"
  # token_guard: colour/radius/type/icon/alpha/button literals may only fall (token_ratchet.txt);
  # strict mode also fails when a count fell without the baseline being lowered.
  TOKEN_RATCHET_STRICT=1 cargo nextest run "${OFFLINE[@]}" --workspace --no-fail-fast -E \
    '(test(fit_) | test(align_tests) | test(narrow_windows_keep) | test(huge_file_tree_audit) | test(settings_panes) | test(migrated_view_modules) | test(shared_controls_keep_four_sided)| test(weighted_fit_never_exceeds) | test(token_guard))'
fi

if [ "$MODE" = full ]; then
  step "structure pixel determinism gate"
  if [ ! -x "$ROOT/target/debug/lumen" ]; then
    fail "target/debug/lumen missing; build lumen before --full"
  else
    scripts/regression_gate.sh check-structure
  fi
fi

if [ "$FAIL" -ne 0 ]; then
  echo "ui_guards: FAILED" >&2
  exit 1
fi
echo "ui_guards: ok ($MODE)"
