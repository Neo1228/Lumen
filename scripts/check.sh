#!/usr/bin/env bash
# One-stop local/CI quality gate.
#   scripts/check.sh            fmt, docs, clippy -D warnings, tests, machete, deny (if installed)
#   scripts/check.sh --gate     ... plus the pixel regression gate (needs a recorded baseline)
#   scripts/check.sh --quick    fmt + clippy only
#   scripts/check.sh --doc      only: `cargo doc --workspace --no-deps` with rustdoc warnings denied
#   scripts/check.sh --flaky [N]  only the flaky-test hunt: N (default 20) stress iterations of the suite
#                               under the `flaky-hunt` nextest profile (retries + flaky-result=fail)
# Env: LOCKED=1 adds --locked (CI), OFFLINE=1 adds --offline (default when .local/toolchain exists),
# Tests use the nextest profile `ci` when $CI is set, else `default` (.config/nextest.toml).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
# shellcheck source=scripts/lib.sh
. "$ROOT/scripts/lib.sh"

use_local_toolchain
cargo_flags

QUICK=0; GATE=0; DOC=0; FLAKY=0; FLAKY_COUNT=20
while [ $# -gt 0 ]; do
  case "$1" in
    --quick) QUICK=1 ;;
    --gate) GATE=1 ;;
    --doc) DOC=1 ;;
    --flaky)
      FLAKY=1
      if [ $# -gt 1 ] && [[ "$2" =~ ^[0-9]+$ ]]; then FLAKY_COUNT="$2"; shift; fi
      ;;
    *) echo "unknown flag: $1" >&2; exit 2 ;;
  esac
  shift
done

step() { printf '\n==> %s\n' "$*"; }

fix_tmpdir

if [ "$DOC" = 1 ]; then
  step "rustdoc (warnings denied)"
  RUSTDOCFLAGS="-D warnings" cargo doc ${FLAGS[@]+"${FLAGS[@]}"} --workspace --no-deps
  exit 0
fi

if [ "$FLAKY" = 1 ]; then
  step "flaky-test hunt ($FLAKY_COUNT iterations, nextest profile flaky-hunt)"
  cargo nextest run ${FLAGS[@]+"${FLAGS[@]}"} --workspace --profile flaky-hunt --stress-count "$FLAKY_COUNT"
  exit 0
fi

step "fmt"
cargo fmt --all --check

# ui_guards.sh runs scripts/check_docs.sh (links, naming, ownership, licences).
step "docs (links, naming, crate READMEs) and UI guards (static)"
scripts/ci/ui_guards.sh --static
scripts/retro_guards.sh

step "clippy (-D warnings)"
cargo clippy ${FLAGS[@]+"${FLAGS[@]}"} --workspace --all-targets -- -D warnings
[ "$QUICK" = 1 ] && exit 0

PROFILE=default
[ -z "${CI:-}" ] || PROFILE=ci
step "tests (nextest profile $PROFILE)"
# Under the host guard: no writes into HOME, no calls to installed tools (bash on Unix only).
RUN=(cargo nextest run)
case "$(uname -s)" in Linux | Darwin) RUN=(scripts/ci/host_guard.sh) ;; esac
"${RUN[@]}" ${FLAGS[@]+"${FLAGS[@]}"} --workspace --profile "$PROFILE" --no-fail-fast
# nextest does not run doctests.
cargo test ${FLAGS[@]+"${FLAGS[@]}"} --workspace --doc

step "machete (unused deps)"
if command -v cargo-machete >/dev/null 2>&1; then
  cargo machete
else
  echo "cargo-machete not installed: skipped"
fi

step "deny (licenses, bans, advisories)"
if command -v cargo-deny >/dev/null 2>&1; then
  # Advisories need the network; offline runs check licenses/bans/sources only.
  if [[ " ${FLAGS[*]} " == *" --offline "* ]]; then
    cargo deny ${FLAGS[@]+"${FLAGS[@]}"} check licenses bans sources
  else
    cargo deny ${FLAGS[@]+"${FLAGS[@]}"} check
  fi
else
  echo "cargo-deny not installed: skipped"
fi

if [ "$GATE" = 1 ]; then
  step "pixel regression gate"
  # The baseline is local: record it on a clean main first.
  scripts/regression_gate.sh check
fi
printf '\nall checks passed\n'
