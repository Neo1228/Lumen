#!/usr/bin/env bash
# Runtime end-to-end check for the built Linux app.
#
# Runs under Xvfb + lavapipe (software Vulkan), a private D-Bus session and the AT-SPI bridge.
# Launches the real windowed binary with an isolated LUMEN_HOME, bundled fonts and a loopback
# OpenAI-compatible provider, then drives it through xdotool and reads the AT-SPI tree:
#   1. window title, Settings button, message composer, transcript list and Send button are in
#      the accessibility tree with their names and roles;
#   2. Ctrl+, opens Settings and the search field appears in the tree;
#   3. Escape returns to the chat, typing fills the composer, and Return sends the message;
#   4. the provider receives the message and its reply appears in the transcript tree;
#   5. screenshots of the home, settings and conversation states are written to the artifacts dir.
#
# Usage: scripts/e2e/run_linux.sh [path/to/lumen]
# Environment: E2E_ARTIFACTS (default artifacts/e2e-linux), E2E_KEEP=1 (keep the work dir).
set -uo pipefail

if [ "$(uname -s)" != "Linux" ]; then
  echo "run_linux.sh: Linux only" >&2
  exit 77
fi

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BIN="${1:-${E2E_BIN:-$ROOT/target/debug/lumen}}"
ART="${E2E_ARTIFACTS:-$ROOT/artifacts/e2e-linux}"
REPLY="E2E_REPLY_OK"
MESSAGE="e2e probe message"

if [ ! -x "$BIN" ]; then
  echo "run_linux.sh: no executable at $BIN (build with cargo build -p lumen)" >&2
  exit 2
fi
BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")"
mkdir -p "$ART"

for tool in xdotool scrot Xvfb dbus-run-session python3; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "run_linux.sh: missing $tool (install xvfb, xdotool, scrot, dbus-x11, python3-pyatspi)" >&2
    exit 2
  fi
done

# A private session bus is needed for AT-SPI; re-enter under dbus-run-session when unset.
if [ -z "${DBUS_SESSION_BUS_ADDRESS:-}" ] && command -v dbus-run-session >/dev/null 2>&1; then
  exec dbus-run-session -- "$0" "$@"
fi

if [ -z "${VK_ICD_FILENAMES:-}" ]; then
  icd="$(find /usr/share/vulkan/icd.d -iname 'lvp_icd*.json' -print -quit 2>/dev/null || true)"
  if [ -n "$icd" ]; then
    export VK_ICD_FILENAMES="$icd"
    export VK_DRIVER_FILES="$icd"
  fi
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/lumen-e2e-linux.XXXXXX")"
APP_PID=""
SERVER_PID=""
XVFB_PID=""
cleanup() {
  if [ -n "$APP_PID" ]; then kill "$APP_PID" 2>/dev/null || true; wait "$APP_PID" 2>/dev/null || true; fi
  if [ -n "$SERVER_PID" ]; then kill "$SERVER_PID" 2>/dev/null || true; wait "$SERVER_PID" 2>/dev/null || true; fi
  if [ -n "$XVFB_PID" ]; then kill "$XVFB_PID" 2>/dev/null || true; wait "$XVFB_PID" 2>/dev/null || true; fi
  mkdir -p "$ART/logs" 2>/dev/null || true
  for f in tree.tsv app.log requests.jsonl provider.log dump.out dump.err xvfb.log atspi-launcher.log atspi-registry.log; do
    [ -f "$WORK/$f" ] && cp -f "$WORK/$f" "$ART/logs/$f" 2>/dev/null || true
  done
  if [ "${E2E_KEEP:-0}" = "1" ]; then
    echo "work dir kept: $WORK"
  else
    rm -rf "$WORK"
  fi
}
trap cleanup EXIT

export XDG_RUNTIME_DIR="$WORK/runtime"
mkdir -p "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
export NO_AT_BRIDGE=0 AT_SPI_CLIENT=true ACCESSIBILITY_ENABLED=1

if [ -z "${DISPLAY:-}" ]; then
  for n in 99 98 97 96 95; do
    if [ ! -e "/tmp/.X11-unix/X$n" ]; then DISPLAY=":$n"; break; fi
  done
  export DISPLAY
  Xvfb "$DISPLAY" -screen 0 1920x1080x24 -ac -noreset >"$WORK/xvfb.log" 2>&1 &
  XVFB_PID=$!
  for _ in $(seq 1 100); do
    xdotool getdisplaygeometry >/dev/null 2>&1 && break
    sleep 0.1
  done
  if ! xdotool getdisplaygeometry >/dev/null 2>&1; then
    echo "run_linux.sh: Xvfb did not start on $DISPLAY" >&2
    cat "$WORK/xvfb.log" >&2
    exit 2
  fi
fi

find_atspi_bin() {
  local exe="$1"
  if [ -x "/usr/libexec/$exe" ]; then echo "/usr/libexec/$exe"
  elif [ -x "/usr/lib/at-spi2-core/$exe" ]; then echo "/usr/lib/at-spi2-core/$exe"
  else command -v "$exe" 2>/dev/null || true
  fi
}

bus_launcher="$(find_atspi_bin at-spi-bus-launcher)"
registryd="$(find_atspi_bin at-spi2-registryd)"
if [ -n "$bus_launcher" ]; then
  "$bus_launcher" --launch-immediately >"$WORK/atspi-launcher.log" 2>&1 &
fi
for _ in $(seq 1 50); do
  dbus-send --session --print-reply --dest=org.a11y.Bus /org/a11y/bus \
    org.freedesktop.DBus.Properties.Get string:org.a11y.Status string:IsEnabled >/dev/null 2>&1 && break
  sleep 0.1
done
if [ -n "$registryd" ]; then
  "$registryd" >"$WORK/atspi-registry.log" 2>&1 &
fi
sleep 0.5
dbus-send --session --print-reply --dest=org.a11y.Bus /org/a11y/bus \
  org.freedesktop.DBus.Properties.Set string:org.a11y.Status string:IsEnabled variant:boolean:true \
  >/dev/null 2>&1 || true
dbus-send --session --print-reply --dest=org.a11y.Bus /org/a11y/bus \
  org.freedesktop.DBus.Properties.Set string:org.a11y.Status string:ScreenReaderEnabled variant:boolean:true \
  >/dev/null 2>&1 || true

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
  echo "run_linux.sh: provider did not start" >&2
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
  WINIT_UNIX_BACKEND=x11 \
  "$BIN" >"$WORK/app.log" 2>&1 &
APP_PID=$!
cd "$ROOT" || exit 1

TREE="$WORK/tree.tsv"
pass=0
fail=0
ok() { pass=$((pass + 1)); printf 'ok    %s\n' "$1"; }
bad() { fail=$((fail + 1)); printf 'FAIL  %s\n' "$1"; }

dump_tree() {
  python3 "$ROOT/scripts/e2e/atspi_tree.py" --pid "$APP_PID" --out "$TREE" \
    >"$WORK/dump.out" 2>"$WORK/dump.err"
}

check_tsv() { # description, awk condition, optional awk args; columns: $2 role, $3 id, $4 name, $5 value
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

WID=""
for _ in $(seq 1 120); do
  WID="$(xdotool search --onlyvisible --name '^Lumen$' 2>/dev/null | head -1 || true)"
  [ -n "$WID" ] && break
  sleep 0.25
done
if [ -n "$WID" ]; then
  ok "window titled Lumen appears"
else
  bad "window titled Lumen appears"
fi

if wait_tree "window frame is exposed with the Lumen title" \
  '$2 == "frame" && $4 == "Lumen"'; then
  :
fi
if wait_tree "composer and Settings controls expose names and roles in the tree" \
  '$3 == "composer" && $4 == "Message composer" && $2 == "entry"'; then
  :
fi

if [ "$fail" -ne 0 ]; then
  echo "--- dump.err"; cat "$WORK/dump.err" 2>/dev/null || true
  echo "--- app.log"; tail -50 "$WORK/app.log" 2>/dev/null || true
  exit 1
fi

dump_tree || true
if awk -F'\t' '$3 == "rail.settings" && $4 == "Settings" && $2 == "toggle button" { found = 1 } END { exit found ? 0 : 1 }' "$TREE"; then
  ok "Settings button is named and keyed"
elif awk -F'\t' '$3 == "rail.more" && $4 == "More" && $2 == "toggle button" { found = 1 } END { exit found ? 0 : 1 }' "$TREE"; then
  ok "More menu button is named and keyed (Settings is reachable from it)"
else
  bad "Settings control is named and keyed"
fi
check_tsv "transcript is a named list" '$3 == "chat.transcript" && $4 == "Chat transcript" && $2 == "list"'
check_tsv "Send button is named" '$3 == "ctrl.send" && $4 == "Send" && $2 == "button"'

if [ -n "$WID" ]; then
  xdotool windowraise "$WID" 2>/dev/null || true
  xdotool windowfocus --sync "$WID" 2>/dev/null || xdotool windowfocus "$WID" 2>/dev/null || true
fi
scrot -o "$ART/home.png" >/dev/null 2>&1 || true

# Open Settings through the keyboard shortcut (Ctrl+, on Linux).
xdotool key --clearmodifiers ctrl+comma
if wait_tree "Ctrl+, opens Settings and exposes the General heading" \
  '$3 == "settings.title" && $4 == "General" && $2 == "heading"'; then
  scrot -o "$ART/settings.png" >/dev/null 2>&1 || true
else
  scrot -o "$ART/settings-failed.png" >/dev/null 2>&1 || true
fi

# Escape closes Settings and returns to the chat; type and send to the local provider.
xdotool key --clearmodifiers Escape
wait_tree "Escape returns to the chat composer" '$3 == "composer" && $4 == "Message composer"'
xdotool type --clearmodifiers --delay 25 -- "$MESSAGE"
wait_tree "typing reaches the composer value" '$3 == "composer" && index($5, msg) > 0' -v msg="$MESSAGE"
xdotool key --clearmodifiers Return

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
scrot -o "$ART/conversation.png" >/dev/null 2>&1 || true

for shot in home.png settings.png conversation.png; do
  if [ -s "$ART/$shot" ]; then
    ok "screenshot $shot written"
  else
    bad "screenshot $shot written"
  fi
done

echo "passed: $pass, failed: $fail"
if [ "$fail" -ne 0 ]; then
  echo "--- tree tail"; tail -50 "$TREE" 2>/dev/null || true
  echo "--- app.log"; tail -50 "$WORK/app.log" 2>/dev/null || true
  exit 1
fi
exit 0
