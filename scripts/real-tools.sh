#!/usr/bin/env bash
# Opt-in real-tool suite: tests that need binaries outside the workspace (Chrome, fish or
# PowerShell, Codex). Each group is skipped, with a printed reason, when its tool is not
# installed; a group that runs must pass. Never part of the default gate.
#   scripts/real-tools.sh
# Env: OFFLINE=1 default when .local/toolchain exists; LOCKED=1 adds --locked (CI).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

# shellcheck source=scripts/lib.sh
. "$ROOT/scripts/lib.sh"
use_local_toolchain
cargo_flags

# These groups drive installed tools, which test builds otherwise refuse to start.
export LUMEN_TEST_REAL_HOST=1

ran=0; skipped=0
run() {
  local label="$1"; shift
  printf '\n==> %s\n' "$label"
  ran=$((ran + 1))
  "$@"
}
skip() {
  printf 'SKIP: %s (%s)\n' "$1" "$2"
  skipped=$((skipped + 1))
}

if [ "${LUMEN_CHROME_E2E:-0}" = 1 ]; then
  run "Chrome: tabs, identity and zoom on a real browser" \
    cargo test ${FLAGS[@]+"${FLAGS[@]}"} -p lumen-integrations --lib real_browser_ -- --ignored --nocapture
  run "Chrome: approval on the phone page" \
    cargo test ${FLAGS[@]+"${FLAGS[@]}"} -p lumen-companion --test phone_page_e2e -- --ignored --nocapture
else
  skip "Chrome e2e" "set LUMEN_CHROME_E2E=1 to run against an installed Chrome/Chromium"
fi

if command -v fish >/dev/null 2>&1 || command -v pwsh >/dev/null 2>&1; then
  run "terminal: fish and PowerShell integration" \
    cargo test ${FLAGS[@]+"${FLAGS[@]}"} -p lumen-terminal --lib tests_integration -- --nocapture
else
  skip "fish/PowerShell" "neither fish nor pwsh is installed"
fi

if command -v codex >/dev/null 2>&1; then
  run "Codex: the app server still accepts the approval policy Lumen needs" \
    cargo test ${FLAGS[@]+"${FLAGS[@]}"} -p lumen-provider --lib still_accepts_untrusted -- --ignored --nocapture
else
  skip "Codex schema" "no codex on PATH"
fi

printf '\nreal-tools: %d groups ran, %d skipped\n' "$ran" "$skipped"
