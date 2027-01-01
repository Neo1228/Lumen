#!/usr/bin/env bash
# UI guards: one command for the checks that caught repeated regressions.
#   scripts/ci/ui_guards.sh            static guards + targeted fit/alignment/narrow/layout tests
#   scripts/ci/ui_guards.sh --static   static guards only (fast, no cargo build; used by check.sh/CI)
# Tests use the existing build cache (no full build is triggered by the script itself).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
# shellcheck source=scripts/lib.sh
. "$ROOT/scripts/lib.sh"

MODE=default
while [ $# -gt 0 ]; do
  case "$1" in
    --static) MODE=static ;;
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
    fail "scene fixture directory left in the repository: ${path#"$ROOT"/}"
  fi
done
if git status --porcelain --untracked-files=all | grep -E '(^|/)scene-[^/]+/?$' >/dev/null; then
  fail "untracked scene directory in git status"
fi

# Only orphans of this checkout's own test runs: other people's live tests run beside this one.
step "orphaned test processes of this checkout"
case "$(uname -s)" in
  Linux | Darwin) scripts/ci/host_guard.sh --strays || fail "orphaned test process still running" ;;
esac

step "no new blocking calls in lumen-state (UI-thread ratchet)"
scripts/ci/ui_thread_guard.sh || fail "ui_thread_guard: new blocking call in crates/lumen-state"

step "forbidden names, links and ownership lint"
scripts/check_docs.sh

step "fit allow-list has no new entries"
allow_dir=apps/lumen/src/view/tests
allow_entries() { grep -Ev '^[[:space:]]*(#|$)' | sort -u || true; }
# HEAD may still hold the entries in several files.
committed=$({ git ls-tree -r --name-only HEAD -- "$allow_dir" | grep -E 'fit_allow(\.txt|\.d/)' |
  while IFS= read -r f; do git show "HEAD:$f"; echo; done; } | allow_entries)
added=$(comm -23 <(allow_entries <"$allow_dir/fit_allow.txt") <(printf '%s\n' "$committed"))
if [ -n "$added" ]; then
  fail "new fit allow-list entries in $allow_dir/fit_allow.txt: $added"
fi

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
  awk 'NF && (NF != 2 || $1 ~ /^#/ || length($2) != 40 || $2 !~ /^[0-9a-f]+$/) { exit 1 }' "$ROOT/$baseline" ||
    fail "malformed baseline line in $baseline"
done
# No CI job renders the scenes, so a new one without a structure entry is caught by its name.
unrecorded=$(comm -23 \
  <(sed -n '/^pub(super) const SCENES:/,/^\];/p' crates/lumen-state/src/scenes/*.rs |
    sed -nE 's/^    \("([^"]+)".*/\1/p' | sort -u) \
  <(awk 'NF { print $1 }' tests/pixel-gate-structure-baseline.txt | sort -u))
if [ -n "$unrecorded" ]; then
  fail "scenes without a structure baseline entry (scripts/regression_gate.sh record-structure): $unrecorded"
fi

if [ "$MODE" = default ]; then
  use_local_toolchain
  cargo_flags
  step "fit, alignment, narrow layout, geometry and settings tests"
  # token_guard: colour/radius/type/icon/alpha/button literals may only fall (token_ratchet.txt);
  # strict mode also fails when a count fell without the baseline being lowered.
  # Through the host guard, which fails on whatever this run leaves behind; it knows no Windows.
  RUN=(cargo nextest run)
  case "$(uname -s)" in Linux | Darwin) RUN=(scripts/ci/host_guard.sh) ;; esac
  TOKEN_RATCHET_STRICT=1 "${RUN[@]}" ${FLAGS[@]+"${FLAGS[@]}"} --workspace --no-fail-fast -E \
    '(test(fit_) | test(align_tests) | test(narrow_windows_keep) | test(huge_file_tree_audit) | test(settings_panes) | test(migrated_view_modules) | test(shared_controls_keep_four_sided)| test(weighted_fit_never_exceeds) | test(token_guard))' ||
    fail "tests failed or left something behind"
fi

if [ "$FAIL" -ne 0 ]; then
  echo "ui_guards: FAILED" >&2
  exit 1
fi
echo "ui_guards: ok ($MODE)"
