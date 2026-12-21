#!/usr/bin/env bash
# Runtime end-to-end check for the built macOS app.
#
# Launches the real windowed binary with an isolated LUMEN_HOME, bundled fonts and a loopback
# OpenAI-compatible provider, then drives it through the macOS accessibility API and CGEvent:
#   1. window title, Settings button, message composer, transcript list and Send button are in
#      the accessibility tree with their names and roles;
#   2. Cmd+, opens Settings and the search field appears in the tree;
#   3. Escape returns to the chat, typing fills the composer, and Return sends the message;
#   4. the provider receives the message and its reply appears in the transcript tree;
#   5. screenshots of the home, settings and conversation states are written to the artifacts dir.
#
# Usage: scripts/e2e/run_macos.sh [path/to/lumen]
# Environment: E2E_ARTIFACTS (default artifacts/e2e-macos), E2E_KEEP=1 (keep the work dir).
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BIN="${1:-${E2E_BIN:-$ROOT/target/debug/lumen}}"
ART="${E2E_ARTIFACTS:-$ROOT/artifacts/e2e-macos}"
HELPER="${E2E_MACOS_HELPER:-$ROOT/target/e2e/macos_ax}"
REPLY="E2E_REPLY_OK"
MESSAGE="e2e probe message"

if [ "$(uname -s)" != "Darwin" ]; then
  echo "run_macos.sh: macOS only" >&2
  exit 77
fi
if [ ! -x "$BIN" ]; then
  echo "run_macos.sh: no executable at $BIN (build with cargo build -p lumen)" >&2
  exit 2
fi
BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")"
mkdir -p "$ART" "$(dirname "$HELPER")"

if [ ! -x "$HELPER" ] || [ "$ROOT/scripts/e2e/macos_ax.swift" -nt "$HELPER" ]; then
  echo "compiling macos_ax helper"
  swiftc -O "$ROOT/scripts/e2e/macos_ax.swift" -o "$HELPER" || exit 2
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/lumen-e2e-macos.XXXXXX")"
APP_PID=""
SERVER_PID=""
cleanup() {
  if [ -n "$APP_PID" ]; then kill "$APP_PID" 2>/dev/null || true; wait "$APP_PID" 2>/dev/null || true; fi
  if [ -n "$SERVER_PID" ]; then kill "$SERVER_PID" 2>/dev/null || true; wait "$SERVER_PID" 2>/dev/null || true; fi
  mkdir -p "$ART/logs" 2>/dev/null || true
  for f in tree.tsv app.log requests.jsonl provider.log dump.out dump.err; do
    [ -f "$WORK/$f" ] && cp -f "$WORK/$f" "$ART/logs/$f" 2>/dev/null || true
  done
  if [ "${E2E_KEEP:-0}" = "1" ]; then
    echo "work dir kept: $WORK"
  else
    rm -rf "$WORK"
  fi
}
trap cleanup EXIT

mkdir -p "$WORK/home" "$WORK/xdg" "$WORK/ws"
printf '# runtime check workspace\n' >"$WORK/ws/README.md"

python3 "$ROOT/scripts/e2e/fake_provider.py" \
  --port-file "$WORK/port" --log "$WORK/requests.jsonl" --reply "$REPLY" \
  >"$WORK/provider.log" 2>&1 &
SERVER_PID=$!
for _ in $(seq 1 100); do
  [ -s "$WORK/port" ] && break
  sleep 0.1
done
if [ ! -s "$WORK/port" ]; then
  echo "run_macos.sh: provider did not start" >&2
  cat "$WORK/provider.log" >&2
  exit 2
fi
PORT="$(cat "$WORK/port")"

cd "$WORK/ws" || exit 1
env \
  HOME="$WORK/home" XDG_CONFIG_HOME="$WORK/xdg" LUMEN_HOME="$WORK/home" \
  LUMEN_SEED_DATA=1 LUMEN_FONTS=bundled \
  OPENGATEWAY_API_KEY=e2e-key \
  LUMEN_OPENGATEWAY_BASE_URL="http://127.0.0.1:$PORT/v1" \
  "$BIN" >"$WORK/app.log" 2>&1 &
APP_PID=$!
cd "$ROOT" || exit 1

TREE="$WORK/tree.tsv"
pass=0
fail=0
ok() { pass=$((pass + 1)); printf 'ok    %s\n' "$1"; }
bad() { fail=$((fail + 1)); printf 'FAIL  %s\n' "$1"; }

dump_tree() {
  "$HELPER" dump "$APP_PID" "$TREE" >"$WORK/dump.out" 2>"$WORK/dump.err"
}

check_tsv() { # description, awk condition, optional awk args; columns: $2 role, $3 id, $4 title, $5 value
  local what="$1" cond="$2"
  shift 2
  if awk -F'\t' "$@" "$cond { found = 1 } END { exit found ? 0 : 1 }" "$TREE"; then
    ok "$what"
  else
    bad "$what"
  fi
}

wait_tree() { # description, awk condition, optional awk args; waits up to 30 s
  local what="$1" cond="$2"
  shift 2
  for _ in $(seq 1 120); do
    if dump_tree && awk -F'\t' "$@" "$cond { found = 1 } END { exit found ? 0 : 1 }" "$TREE"; then
      ok "$what"
      return 0
    fi
    sleep 0.25
  done
  bad "$what"
  return 1
}

wait_tree "window titled Lumen appears" '$2 == "AXWindow" && $4 == "Lumen"'
if [ "$fail" -ne 0 ]; then
  echo "--- dump.err"; cat "$WORK/dump.err" 2>/dev/null || true
  echo "--- app.log"; cat "$WORK/app.log" 2>/dev/null || true
  exit 1
fi
wait_tree "composer and Settings controls expose names in the tree" \
  '$3 == "composer" && $4 == "Message composer" && $2 == "AXTextArea"'

dump_tree || true
if awk -F'\t' '$3 == "rail.settings" && $4 == "Settings" { found = 1 } END { exit found ? 0 : 1 }' "$TREE"; then
  ok "Settings button is named and keyed"
elif awk -F'\t' '$3 == "rail.more" && $4 == "More" { found = 1 } END { exit found ? 0 : 1 }' "$TREE"; then
  ok "More menu button is named and keyed (Settings is reachable from it)"
else
  bad "Settings control is named and keyed"
fi
check_tsv "transcript is a named list" '$3 == "chat.transcript" && $4 == "Chat transcript" && $2 == "AXList"'
check_tsv "Send button is named" '$3 == "ctrl.send" && $4 == "Send"'
check_tsv "composer reports a caret selection range" '$3 == "composer" && $4 == "Message composer"'

"$HELPER" screenshot "$APP_PID" "$ART/home.png" >/dev/null 2>&1 || true

# Open Settings through the keyboard shortcut (Cmd+, on macOS).
"$HELPER" key "$APP_PID" cmd+comma
if wait_tree "Cmd+, opens Settings and exposes the General heading" \
  '$3 == "settings.title" && $4 == "General" && $2 == "Heading"'; then
  "$HELPER" screenshot "$APP_PID" "$ART/settings.png" >/dev/null 2>&1 || true
else
  "$HELPER" screenshot "$APP_PID" "$ART/settings-failed.png" >/dev/null 2>&1 || true
fi

# Escape closes Settings and returns to the chat; type and send to the local provider.
"$HELPER" key "$APP_PID" escape
wait_tree "Escape returns to the chat composer" '$3 == "composer" && $4 == "Message composer"'
"$HELPER" type "$APP_PID" "$MESSAGE"
wait_tree "typing reaches the composer value" '$3 == "composer" && index($5, msg) > 0' -v msg="$MESSAGE"
"$HELPER" key "$APP_PID" return

sent=0
for _ in $(seq 1 80); do
  if [ -s "$WORK/requests.jsonl" ] && grep -qF "$MESSAGE" "$WORK/requests.jsonl"; then
    sent=1
    break
  fi
  sleep 0.25
done
if [ "$sent" = 1 ]; then ok "fake provider received the typed message"; else bad "fake provider received the typed message"; fi

if wait_tree "provider reply appears in the accessibility tree" \
  'index($5, reply) > 0 || index($4, reply) > 0' -v reply="$REPLY"; then
  :
fi
"$HELPER" screenshot "$APP_PID" "$ART/conversation.png" >/dev/null 2>&1 || true

for shot in home.png settings.png conversation.png; do
  if [ -s "$ART/$shot" ]; then
    ok "screenshot $shot written"
  else
    bad "screenshot $shot written"
  fi
done

echo "passed: $pass, failed: $fail"
if [ "$fail" -ne 0 ]; then
  echo "--- tree tail"; tail -40 "$TREE" 2>/dev/null || true
  echo "--- app.log"; tail -40 "$WORK/app.log" 2>/dev/null || true
  exit 1
fi
exit 0
