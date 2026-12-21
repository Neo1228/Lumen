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
  "browser-live:browser-live"
)

for pair in "${SHOTS[@]}"; do
  name="${pair%%:*}"
  scene="${pair#*:}"
  home="$(mktemp -d "${TMPDIR:-/tmp}/lumen-shot-XXXXXX")"
  LUMEN_FONTS=bundled LUMEN_HOME="$home" LUMEN_SEED_DATA=1 "$BIN" \
    --scene "$scene" --snap "$OUT/$name.png" --size 1568x1005 --scale 2 >/dev/null
  rm -rf "$home"
  printf 'wrote %s (%s)\n' "$OUT/$name.png" "$scene"
done
