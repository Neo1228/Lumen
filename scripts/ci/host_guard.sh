#!/usr/bin/env bash
# Run the test suite and fail when it touches the machine it runs on: a write into the home folder,
# or a call to an installed tool that holds an account or reaches the network, a device or the
# desktop. Test builds refuse both (crates/common/src/host.rs); this catches what gets around it.
#
#   scripts/ci/host_guard.sh [cargo nextest run arguments...]
#   (default arguments: --workspace --profile ci --no-fail-fast)
#
# The run gets an empty HOME, a fresh TMPDIR and logging stand-ins for the tools first on PATH.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
cd "$ROOT"
[ $# -gt 0 ] || set -- --workspace --profile ci --no-fail-fast

# HOME and the stand-ins must lie outside the scratch folders, or test builds would accept them.
TEMP="${TMPDIR:-/tmp}"
case "$ROOT/" in
  /tmp/* | /private/tmp/* | "${TEMP%/}"/*)
    echo "host guard: the checkout must not be inside a temporary folder: $ROOT" >&2
    exit 2
    ;;
esac
GUARD="$ROOT/target/host-guard"
rm -rf "$GUARD"
mkdir -p "$GUARD/home" "$GUARD/bin"
SCRATCH="$(mktemp -d /tmp/lumen-guard.XXXXXX)"
trap 'rm -rf "$SCRATCH"' EXIT

CALLS="$GUARD/calls.log"
cat >"$GUARD/bin/stand-in" <<EOF
#!/bin/sh
printf '%s | %s %s\n' "\${NEXTEST_TEST_NAME:-?}" "\${0##*/}" "\$(printf '%s' "\$*" | tr '\n' ' ' | cut -c1-160)" >>"$CALLS"
exit 127
EOF
chmod +x "$GUARD/bin/stand-in"
for tool in claude codex gemini opencode omp pi gh glab adb emulator npx npm ssh scp tailscale \
  security secret-tool osascript open xdg-open pbcopy pbpaste afplay paplay say screencapture \
  docker defaults gsettings notify-send gdbus dbus-send xdotool login-shell \
  git-credential-osxkeychain git-credential-manager git-credential-libsecret \
  git-credential-store git-credential-cache; do
  ln -s stand-in "$GUARD/bin/$tool"
done

# The toolchain keeps its own folders once HOME moves.
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export PATH="$GUARD/bin:$PATH"
export HOME="$GUARD/home" TMPDIR="$SCRATCH" SHELL="$GUARD/bin/login-shell"
# git finds its own helpers before PATH, so name the stand-in as the only credential helper.
export GIT_TERMINAL_PROMPT=0 GIT_CONFIG_COUNT=2 \
  GIT_CONFIG_KEY_0=credential.helper GIT_CONFIG_VALUE_0='' \
  GIT_CONFIG_KEY_1=credential.helper GIT_CONFIG_VALUE_1="$GUARD/bin/git-credential-store"
unset LUMEN_TEST_REAL_HOST
# The Linux graphics driver caches compiled shaders under HOME; that is not the suite's write.
export MESA_SHADER_CACHE_DISABLE=true

status=0
cargo nextest run "$@" || status=$?

if [ -s "$CALLS" ]; then
  echo "host guard: the suite called installed tools:" >&2
  sort "$CALLS" | uniq -c >&2
  status=1
fi
# Writes into HOME itself, and into the stand-in a test build uses for the default home.
written="$(
  find "$GUARD/home" -mindepth 1
  find "$SCRATCH" -maxdepth 4 -path "$SCRATCH/lumen-test-home-*"
)"
if [ -n "$written" ]; then
  echo "host guard: the suite wrote into the home folder (first 50 paths):" >&2
  printf '%s\n' "$written" | head -n 50 >&2
  status=1
fi
[ "$status" -eq 0 ] && echo "host guard: no home writes, no host tool calls"
exit "$status"
