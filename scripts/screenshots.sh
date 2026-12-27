#!/usr/bin/env bash
# Capture the 2x documentation screenshots in docs/screenshots from deterministic scenes.
#
# Each image is rendered from a throwaway copy of the tracked files at a neutral path, with its own
# home and data folder and an empty environment, so nothing from this machine shows up.
# Frame: 1568x1005 logical at 2x (3136x2010).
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
OUT="$(cd "$OUT" && pwd)"

# Fixed workspace: tracked files only, at a fixed path, so screenshots never pick up untracked
# or dirty working-tree changes and keep the same file tree between runs.
WS_ROOT="${SHOT_WS:-/tmp/lumen-shot-ws}"
LOCK="$WS_ROOT.lock"
until mkdir "$LOCK" 2>/dev/null; do sleep 1; done
cleanup_ws() { rm -rf "$WS_ROOT"; rmdir "$LOCK" 2>/dev/null || true; }
trap cleanup_ws EXIT
rm -rf "$WS_ROOT" && mkdir -p "$WS_ROOT/lumen" "$WS_ROOT/bin"
git -C "$ROOT" archive HEAD | tar -x -C "$WS_ROOT/lumen"
# A repository of its own, so the inspector offers the Git tabs.
(
  cd "$WS_ROOT/lumen"
  export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
  git init -q -b main
  git add -A
  git -c user.name=dev -c user.email=dev@localhost commit -q -m "Initial commit"
)

# A stand-in that only has to be found on PATH, so the composer can name an installed agent.
printf '#!/bin/sh\nexit 1\n' > "$WS_ROOT/bin/claude"
chmod +x "$WS_ROOT/bin/claude"

# Input scripts applied after a scene.
MODEL='{"type":"text","text":"/model sonnet"},{"type":"key","key":"Enter"}'
printf '[%s]' "$MODEL" > "$WS_ROOT/model.json"
# Scenes that leave the focus elsewhere, or a turn running, name the model through the picker.
PICK='{"type":"click","key":"ctrl.model"},{"type":"text","text":"sonnet"},{"type":"click","key":"pick.claude-cli::sonnet"}'
printf '[%s]' "$PICK" > "$WS_ROOT/pick.json"
# The board is a modal over the chat: close it, pick the model, open it again.
printf '[{"type":"key","key":"Escape"},%s,{"type":"text","text":"/worktree board"},{"type":"key","key":"Enter"}]' \
  "$MODEL" > "$WS_ROOT/board.json"
printf '[{"type":"click","key":"browser.devtools.toggle"}]' > "$WS_ROOT/devtools.json"
# The first Enter completes the command, the second runs it. "All" keeps the fixed dates in range.
printf '[{"type":"text","text":"/stats"},{"type":"key","key":"Enter"},{"type":"key","key":"Enter"},{"type":"click","key":"stats.range.All"}]' \
  > "$WS_ROOT/stats.json"

# Usage ledger for the Stats page: day offset, session, model, input, output, cached, cost.
write_ledger() {
  local day session model input output cached cost
  while read -r day session model input output cached cost; do
    printf '{"ts":%s,"session_id":"%s","workspace":"%s","provider":"claude-cli","model":"%s","input_tokens":%s,"output_tokens":%s,"cached_tokens":%s,"cost_usd":%s}\n' \
      "$((1797336949 + day * 86400))" "$session" "$WS_ROOT/lumen" "$model" "$input" "$output" "$cached" "$cost"
  done <<'ROWS' > "$1/usage.jsonl"
0 s1 sonnet 18400 3100 9000 0.041
0 s2 opus 9200 1800 2400 0.018
1 s1 sonnet 22000 4400 11500 0.052
2 s2 opus 14800 2900 4200 0.027
2 s3 sonnet 7600 1250 3100 0.014
3 s1 sonnet 31200 6300 16000 0.074
3 s3 opus 12400 2200 3900 0.022
4 s2 opus 26500 5100 8800 0.049
4 s3 sonnet 19700 3800 9400 0.044
4 s1 sonnet 11300 2400 5200 0.028
ROWS
}

# name:scene:script, used by README.md and the website. An empty scene starts the app as is.
SHOTS=(
  "home:home:model"
  "chat:agents:model"
  "approval-diff:approval-diff:model"
  "editor-tabs:editor-tabs:"
  "terminal:split:model"
  "settings:settings:"
  "stats::stats"
  "board:workspace-board:board"
  "browser-live:browser-newtab:devtools"
  "split-diff:split-chat-editable-diff:model"
  "remote-chat:remote-chat:"
  "search:search:pick"
  "subagents:chat-subagents-running:pick"
  "diff-authors:scm-diff-authors:"
  "tasks:task-group:"
  "orchestration:orchestration:"
  "managed-settings:settings-managed:"
)

for shot in "${SHOTS[@]}"; do
  IFS=: read -r name scene script <<< "$shot"
  home="$WS_ROOT/home-$name"
  mkdir -p "$home"
  # A neutral shell prompt: the default one would publish the user and host names.
  printf "PROMPT='%%1~ %%%% '\nunsetopt PROMPT_SP\n" > "$home/.zshrc"
  printf "PS1='\\\\W \\\\$ '\n" > "$home/.bashrc"
  printf '{"follow_system_theme":false}' > "$home/preferences.json"
  args=()
  [ -n "$scene" ] && args+=(--scene "$scene")
  [ -n "$script" ] && args+=(--script "$WS_ROOT/$script.json")
  [ "$name" = stats ] && write_ledger "$home"
  (cd "$WS_ROOT/lumen" && env -i PATH="$WS_ROOT/bin:/usr/bin:/bin" SHELL=/bin/zsh LANG=en_US.UTF-8 \
    LUMEN_FONTS=bundled HOME="$home" ZDOTDIR="$home" LUMEN_HOME="$home" LUMEN_SEED_DATA=1 "$BIN" \
    "${args[@]}" --snap "$OUT/$name.png" --size 1568x1005 --scale 2 >/dev/null)
  printf 'wrote %s (%s)\n' "$OUT/$name.png" "${scene:-app}"
done
