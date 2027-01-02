#!/usr/bin/env bash
# The local loop for the current branch: only the crates with a changed file, never the workspace.
# CI runs everything else (docs/development/fast-loop.md).
#
# Usage: scripts/dev/quick.sh [NEXTEST_FILTER]     e.g. scripts/dev/quick.sh 'test(/dialog/)'
#
# Stops at the first failing stage and prints the time of each one. BASE (default origin/main)
# is the branch compared against.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
# shellcheck source=scripts/lib.sh
. "$ROOT/scripts/lib.sh"
use_local_toolchain
fix_tmpdir
cargo_flags

[ $# -le 1 ] || { echo "usage: $0 [NEXTEST_FILTER]" >&2; exit 2; }

listed="$(python3 scripts/ci/test_plan.py touched "${BASE:-origin/main}")"
packages=()
while IFS= read -r name; do
    [ -z "$name" ] || packages+=(-p "$name")
done <<<"$listed"
if [ ${#packages[@]} -gt 0 ]; then
    echo "crates: $(tr '\n' ' ' <<<"$listed")"
else
    echo "crates: none changed, so only format and guards run"
fi

TIMES=()
report() {
    [ ${#TIMES[@]} -eq 0 ] || printf '\nquick:\n%s\n' "$(printf '  %s\n' "${TIMES[@]}")"
}
trap report EXIT

stage() {
    local name="$1" started=$SECONDS result=ok
    shift
    printf '\n==> %s\n' "$name"
    "$@" || result=FAILED
    TIMES+=("$(printf '%-8s %-6s %4ss' "$name" "$result" $((SECONDS - started)))")
    [ "$result" = ok ] || exit 1
}

stage fmt cargo fmt --all --check
if [ ${#packages[@]} -gt 0 ]; then
    flags=(${FLAGS[@]+"${FLAGS[@]}"} "${packages[@]}")
    stage check cargo check "${flags[@]}" --all-targets
    stage clippy cargo clippy "${flags[@]}" --all-targets -- -D warnings
    filter=()
    [ -z "${1:-}" ] || filter=(-E "$1")
    stage tests cargo nextest run "${flags[@]}" --no-tests warn ${filter[@]+"${filter[@]}"}
fi
stage guards scripts/ci/preflight.sh fmt guards
