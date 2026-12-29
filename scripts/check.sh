#!/usr/bin/env bash
# One-stop local/CI quality gate.
#   scripts/check.sh            fmt, docs, clippy -D warnings, tests, machete, deny (if installed)
#   scripts/check.sh --gate     ... plus the pixel regression gate (needs a recorded baseline)
#   scripts/check.sh --quick    fmt + clippy only
#   scripts/check.sh --doc      only: `cargo doc --workspace --no-deps` with rustdoc warnings denied
#   scripts/check.sh --flaky [N]  only the flaky-test hunt: N (default 20) stress iterations of the suite
#                               under the `flaky-hunt` nextest profile (retries + flaky-result=fail)
# Env: LOCKED=1 adds --locked (CI), OFFLINE=1 adds --offline (default when .local/toolchain exists),
#      GATE_BASELINE=path (default tests/pixel-gate-baseline.txt),
#      NEXTEST_PROFILE=name (default: `ci` when $CI is set, else `default`; see .config/nextest.toml).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if [ -x "$ROOT/.local/toolchain/bin/cargo" ]; then
  export PATH="$ROOT/.local/toolchain/bin:$ROOT/.local/cargo/bin:$PATH"
  export CARGO_HOME="${CARGO_HOME:-$ROOT/.local/cargo}"
fi

FLAGS=()
[ "${LOCKED:-0}" = 1 ] && FLAGS+=(--locked)
# Default to --offline when the project-local toolchain (sandbox) is present.
if [ -x "$ROOT/.local/toolchain/bin/cargo" ]; then OFFLINE="${OFFLINE:-1}"; fi
[ "${OFFLINE:-0}" = 1 ] && FLAGS+=(--offline)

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

# Several tests run git in their temp dir and expect "not a repository". A TMPDIR inside any work tree
# (this checkout, or a home directory under version control) makes git find that repository instead, so
# fall back to /tmp (docs/refactor/07-flaky-tests.md, "git / temp dir inside a repository").
if git -C "${TMPDIR:-/tmp}" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  echo "TMPDIR (${TMPDIR:-/tmp}) is inside a git work tree; using /tmp for tests" >&2
  export TMPDIR=/tmp
fi

if [ "$DOC" = 1 ]; then
  step "rustdoc (warnings denied)"
  RUSTDOCFLAGS="-D warnings" cargo doc "${FLAGS[@]}" --workspace --no-deps
  exit 0
fi

if [ "$FLAKY" = 1 ]; then
  step "flaky-test hunt ($FLAKY_COUNT iterations, nextest profile flaky-hunt)"
  cargo nextest --version >/dev/null 2>&1 || { echo "cargo-nextest is required for --flaky" >&2; exit 2; }
  cargo nextest run "${FLAGS[@]}" --workspace --profile flaky-hunt --stress-count "$FLAKY_COUNT"
  exit 0
fi

step "fmt"
cargo fmt --all --check

# ui_guards.sh runs scripts/check_docs.sh (links, naming, ownership, licences).
step "docs (links, naming, crate READMEs) and UI guards (static)"
scripts/ci/ui_guards.sh --static
scripts/retro_guards.sh

step "clippy (-D warnings)"
cargo clippy "${FLAGS[@]}" --workspace --all-targets -- -D warnings
[ "$QUICK" = 1 ] && exit 0

step "tests"
if cargo nextest --version >/dev/null 2>&1; then
  PROFILE="${NEXTEST_PROFILE:-$([ -n "${CI:-}" ] && echo ci || echo default)}"
  echo "nextest profile: $PROFILE (.config/nextest.toml)"
  # Under the host guard: no writes into HOME, no calls to installed tools (bash on Unix only).
  RUN=(cargo nextest run)
  case "$(uname -s)" in Linux | Darwin) RUN=(scripts/ci/host_guard.sh) ;; esac
  "${RUN[@]}" "${FLAGS[@]}" --workspace --profile "$PROFILE" --no-fail-fast
  # nextest does not run doctests.
  cargo test "${FLAGS[@]}" --workspace --doc
else
  echo "cargo-nextest not installed: falling back to cargo test (no per-test timeouts or test groups)"
  cargo test "${FLAGS[@]}" --workspace --no-fail-fast
fi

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
    cargo deny "${FLAGS[@]}" check licenses bans sources
  else
    cargo deny "${FLAGS[@]}" check
  fi
else
  echo "cargo-deny not installed: skipped"
fi

if [ "$GATE" = 1 ]; then
  step "pixel regression gate"
  baseline="${GATE_BASELINE:-$ROOT/tests/pixel-gate-baseline.txt}"
  if [ -s "$baseline" ]; then
    scripts/regression_gate.sh check "$baseline"
  else
    echo "no local pixel baseline: run scripts/regression_gate.sh record $baseline on a clean main first"
    exit 1
  fi
fi
printf '\nall checks passed\n'
