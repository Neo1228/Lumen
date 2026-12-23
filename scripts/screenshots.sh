#!/usr/bin/env bash
# Capture the 2x documentation screenshots in docs/screenshots from deterministic scenes.
#
# Each image is rendered from the repository root so the inspector tree and the files the
# editor scenes open match the checked-out tree. Frame: 1568x1005 logical at 2x (3136x2010).
#
# Usage: scripts/screenshots.sh [OUT_DIR]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

CARGO="${CARGO:-$ROOT/.local/toolchain/bin/cargo}"
if [ ! -x "$CARGO" ]; then
  CARGO="$(command -v cargo)"
fi
export CARGO_HOME="${CARGO_HOME:-$ROOT/.local/cargo}"

BUILD_FLAGS=""
[ "${LOCKED:-0}" = 1 ] && BUILD_FLAGS="$BUILD_FLAGS --locked"
if [ -x "$ROOT/.local/toolchain/bin/cargo" ]; then OFFLINE="${OFFLINE:-1}"; fi
[ "${OFFLINE:-0}" = 1 ] && BUILD_FLAGS="$BUILD_FLAGS --offline"
if [ -n "${LUMEN_BIN:-}" ]; then
  BIN="$LUMEN_BIN"
else
  # shellcheck disable=SC2086
  "$CARGO" build $BUILD_FLAGS -q -p lumen
  BIN="${CARGO_TARGET_DIR:-$ROOT/target}/debug/lumen"
fi

OUT="${1:-$ROOT/docs/screenshots}"
mkdir -p "$OUT"

# Fixed workspace: tracked files only, at a fixed path, so screenshots never pick up untracked
# or dirty working-tree changes and keep the same file tree between runs.
WS_ROOT="${TMPDIR:-/tmp}/lumen-shot-ws"
LOCK="$WS_ROOT.lock"
until mkdir "$LOCK" 2>/dev/null; do sleep 1; done
cleanup_ws() { rm -rf "$WS_ROOT"; rmdir "$LOCK" 2>/dev/null || true; }
trap cleanup_ws EXIT
rm -rf "$WS_ROOT" && mkdir -p "$WS_ROOT/lumen"
git -C "$ROOT" archive HEAD | tar -x -C "$WS_ROOT/lumen"

# name:scene pairs used by README.md and the guide pages.
SHOTS=(
  "home:home"
  "chat:agents"
  "approval-diff:approval-diff"
  "editor-tabs:editor-tabs"
  "terminal:split"
  "settings:settings"
  "stats:stats"
  "board:workspace-board"
  "browser-live:browser-newtab"
)

for pair in "${SHOTS[@]}"; do
  name="${pair%%:*}"
  scene="${pair#*:}"
  home="$WS_ROOT/home-$name"
  rm -rf "$home" && mkdir -p "$home"
  # A neutral shell prompt: the default one would publish the user and host names.
  printf "PROMPT='%%1~ %%%% '\nunsetopt PROMPT_SP\n" > "$home/.zshrc"
  printf "PS1='\\\\W \\\\$ '\n" > "$home/.bashrc"
  (cd "$WS_ROOT/lumen" && LUMEN_FONTS=bundled HOME="$home" ZDOTDIR="$home" LUMEN_HOME="$home" LUMEN_SEED_DATA=1 "$BIN" \
    --scene "$scene" --snap "$OUT/$name.png" --size 1568x1005 --scale 2 >/dev/null)
  printf 'wrote %s (%s)\n' "$OUT/$name.png" "$scene"
done
