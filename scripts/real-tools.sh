#!/usr/bin/env bash
# Opt-in real-tool suite: tests that need binaries outside the workspace (rust-analyzer,
# lldb-dap/debugpy, Chrome, vim/less/top). Each group is skipped, with a printed reason, when
# its tool is not installed; a group that runs must pass. Never part of the default gate.
#   scripts/real-tools.sh
# Env: OFFLINE=1 default when .local/toolchain exists; LOCKED=1 adds --locked (CI).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if [ -x "$ROOT/.local/toolchain/bin/cargo" ]; then
  export PATH="$ROOT/.local/toolchain/bin:$ROOT/.local/cargo/bin:$PATH"
  export CARGO_HOME="${CARGO_HOME:-$ROOT/.local/cargo}"
fi
FLAGS=()
[ "${LOCKED:-0}" = 1 ] && FLAGS+=(--locked)
if [ -x "$ROOT/.local/toolchain/bin/cargo" ]; then OFFLINE="${OFFLINE:-1}"; fi
[ "${OFFLINE:-0}" = 1 ] && FLAGS+=(--offline)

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

if command -v rust-analyzer >/dev/null 2>&1 && rust-analyzer --version >/dev/null 2>&1; then
  run "rust-analyzer: real client test" \
    cargo test "${FLAGS[@]}" -p lumen-editor --test real_rust_analyzer -- --ignored --nocapture
  run "rust-analyzer: diagnostics from the in-crate test" \
    cargo test "${FLAGS[@]}" -p lumen-editor --lib \
      rust_analyzer_publishes_diagnostics_for_a_broken_file_when_installed -- --ignored --nocapture
else
  skip "rust-analyzer" "no working rust-analyzer on PATH (LUMEN_RA_BIN also unset)"
fi

if [ -n "${LUMEN_DAP_BIN:-}" ] && [ -x "${LUMEN_DAP_BIN}" ]; then
  run "DAP: lldb-dap adapter tests" \
    cargo test "${FLAGS[@]}" -p lumen-state --lib real_adapter -- --ignored --nocapture
else
  skip "DAP adapter" "set LUMEN_DAP_BIN to an executable DAP adapter (e.g. lldb-dap)"
fi

if command -v python3 >/dev/null 2>&1 && python3 -c 'import debugpy' >/dev/null 2>&1; then
  export LUMEN_DEBUGPY=1
  run "DAP: debugpy tests" \
    cargo test "${FLAGS[@]}" -p lumen-state --lib real_debugpy -- --ignored --nocapture
else
  skip "debugpy" "python3 with the debugpy module is not installed"
fi

if [ "${LUMEN_CHROME_E2E:-0}" = 1 ]; then
  run "Chrome: headless end-to-end" \
    cargo test "${FLAGS[@]}" -p lumen-integrations --lib real_headless_chrome_e2e -- --ignored --nocapture
  run "Chrome: approval on the phone page" \
    cargo test "${FLAGS[@]}" -p lumen-companion --test phone_page_e2e -- --ignored --nocapture
else
  skip "Chrome e2e" "set LUMEN_CHROME_E2E=1 to run against an installed Chrome/Chromium"
fi

if command -v vim >/dev/null 2>&1 && command -v less >/dev/null 2>&1 && command -v top >/dev/null 2>&1; then
  run "terminal: vim, less, top on a real PTY" \
    cargo test "${FLAGS[@]}" -p lumen-terminal --lib tests_programs -- --ignored --nocapture
else
  skip "vim/less/top" "one of vim, less, top is not installed"
fi

printf '\nreal-tools: %d groups ran, %d skipped\n' "$ran" "$skipped"
