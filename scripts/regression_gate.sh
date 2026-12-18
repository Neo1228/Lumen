#!/usr/bin/env bash
# Behaviour-neutral refactor gate: renders every Lumen scene headlessly at 2x and
# compares sha1 hashes (PNG for static scenes, normalised --tree dump for scenes that
# show live PTY text) against a recorded baseline.
#
# Usage: scripts/regression_gate.sh record|check [BASELINE_FILE]
set -euo pipefail

MODE="${1:-check}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BASELINE="${2:-${TMPDIR:-/tmp}/lumen-gate-baseline.txt}"
cd "$ROOT"

CARGO="${CARGO:-$ROOT/.local/toolchain/bin/cargo}"
[ -x "$CARGO" ] || CARGO="$(command -v cargo)"
export CARGO_HOME="${CARGO_HOME:-$ROOT/.local/cargo}"
# LUMEN_BIN: use a prebuilt binary (e.g. from a pristine checkout) instead of building.
if [ -n "${LUMEN_BIN:-}" ]; then
  BIN="$LUMEN_BIN"
else
  "$CARGO" build --offline -q -p lumen
  BIN="$ROOT/target/debug/lumen"
fi

# Fixed working directory: the inspector file tree shows the cwd listing. Concurrent gate
# runs would delete each other's workspace, so serialise them with a mkdir lock.
LOCK="/tmp/lumen-gate.lock"
until mkdir "$LOCK" 2>/dev/null; do
  # Reclaim a lock older than 15 minutes (crashed run).
  if [ -n "$(find "$LOCK" -maxdepth 0 -mmin +15 2>/dev/null)" ]; then rmdir "$LOCK" 2>/dev/null || true; fi
  sleep 2
done
trap 'rmdir "$LOCK" 2>/dev/null || true' EXIT
WS="/tmp/lumen-gate-ws"
rm -rf "$WS" && mkdir -p "$WS/src" "$WS/docs"
printf '# gate\n' >"$WS/README.md"
printf 'fn main() {}\n' >"$WS/src/main.rs"
printf '[package]\nname = "gate"\n' >"$WS/Cargo.toml"
printf 'notes\n' >"$WS/docs/notes.md"

SCENES=(home viewer agents quick jump settings inbox inbox-populated light light-settings
  split nested nested-light approval approval-full worker context
  editor-tabs editor-split editor-symbols editor-table stats history artifacts skills
  settings-accounts toasts approval-diff context-panel workspace-board light-toasts
  light-workspace-board app-menu app-menu-recent about-dialog browser-live)
LIVE=(split nested nested-light) # contain a live PTY: compare the normalised tree instead

is_live() { local s; for s in "${LIVE[@]}"; do [ "$s" = "$1" ] && return 0; done; return 1; }

# Live scenes: the terminal pane shows whatever the shell printed before the snapshot
# (prompt, cursor column), which depends on scheduling. Drop the terminal rows (every
# line below the 1px divider under the pane header, inside `*.terminal.body`) and keep
# everything else: tabs, header buttons, rail, status bar and all other panes still
# count. Session ids embed wall-clock seconds, so those are normalised too.
normalise_tree() {
  sed -E 's/(s[0-9]+)-[0-9]{9,}/\1-T/g; s/lumen-gate-[A-Za-z0-9]+/lumen-gate-X/g; s/sh-[0-9.]+[$#%] *//g' "$1" | awk '
    function indent(line) { match(line, /^ */); return RLENGTH }
    {
      depth = indent($0)
      if (body >= 0 && depth > body) {
        if (rows) next                          # terminal row: volatile
        if ($0 ~ /\[[0-9.-]+,[0-9.-]+ [0-9.]+x1\]$/) rows = 1  # the divider ends the header
        print; next
      }
      body = -1; rows = 0
      if ($0 ~ /key=[^ ]*terminal\.body /) { body = depth }
      print
    }
    BEGIN { body = -1; rows = 0 }'
}

# Render one scene and print its hash. PNG hash for static scenes, normalised tree hash
# for live ones.
render_scene() {
  local scene="$1" home png hash
  home="$(mktemp -d "${TMPDIR:-/tmp}/lumen-gate-XXXXXX")"
  png="$home/out.png"
  if is_live "$scene"; then
    (cd "$WS" && LUMEN_HOME="$home" LUMEN_SEED_DATA=1 "$BIN" --scene "$scene" \
      --tree "$home/tree.txt" --size 1512x948 --scale 2 >/dev/null)
    hash="$(normalise_tree "$home/tree.txt" | shasum | cut -c1-40)"
  else
    (cd "$WS" && LUMEN_HOME="$home" LUMEN_SEED_DATA=1 "$BIN" --scene "$scene" \
      --snap "$png" --size 1512x948 --scale 2 >/dev/null)
    hash="$(shasum "$png" | cut -c1-40)"
  fi
  rm -rf "$home"
  printf '%s\n' "$hash"
}

# A mismatch is re-rendered up to ATTEMPTS times in total: a real difference repeats on
# every attempt, scheduling noise (a caret blink or a late PTY write on a loaded machine)
# does not. A scene that only matches on a retry is listed as unstable.
ATTEMPTS="${GATE_ATTEMPTS:-3}"
base_hash() { awk -v scene="$1" '$1 == scene { print $2 }' "$BASELINE"; }

out="$(mktemp)"
unstable=()
for scene in "${SCENES[@]}"; do
  hash="$(render_scene "$scene")"
  if [ "$MODE" = check ] && [ "$hash" != "$(base_hash "$scene")" ]; then
    for attempt in $(seq 2 "$ATTEMPTS"); do
      retry="$(render_scene "$scene")"
      if [ "$retry" = "$(base_hash "$scene")" ]; then
        hash="$retry"; unstable+=("$scene (matched on attempt $attempt)"); break
      fi
      hash="$retry"
    done
  fi
  printf '%s %s\n' "$scene" "$hash" >>"$out"
done
rm -rf "$WS"

case "$MODE" in
  record) cp "$out" "$BASELINE"; echo "recorded $(wc -l <"$BASELINE") scenes -> $BASELINE" ;;
  check)
    for item in ${unstable[@]+"${unstable[@]}"}; do echo "gate: unstable scene $item" >&2; done
    if diff -u "$BASELINE" "$out"; then echo "gate: all $(wc -l <"$out") scenes identical"; else echo "gate: MISMATCH"; exit 1; fi ;;
  *) echo "usage: $0 record|check [BASELINE]" >&2; exit 2 ;;
esac
