#!/usr/bin/env bash
# Capture reproducible 2x screenshots for visual checks.
#
# Use `--scale 2` with a fixed logical frame so typography and borders stay
# crisp and captures from different runs line up pixel for pixel.
#
# Usage: scripts/capture.sh [OUT_DIR]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
# shellcheck source=scripts/lib.sh
. "$ROOT/scripts/lib.sh"
build_lumen
OUT="${1:-${CARGO_TARGET_DIR:-$ROOT/target}/capture}"
mkdir -p "$OUT"

# Fixed workspace: tracked files only at a fixed path for deterministic file-tree scenes.
WS_ROOT="${TMPDIR:-/tmp}/lumen-capture-ws"
LOCK="$WS_ROOT.lock"
until mkdir "$LOCK" 2>/dev/null; do sleep 1; done
cleanup_ws() { rm -rf "$WS_ROOT"; rmdir "$LOCK" 2>/dev/null || true; }
trap cleanup_ws EXIT
rm -rf "$WS_ROOT" && mkdir -p "$WS_ROOT/lumen"
git -C "$ROOT" archive HEAD | tar -x -C "$WS_ROOT/lumen"

capture() {
  local name="${1%%:*}" scene="${1##*:}"
  local home="$WS_ROOT/home-$name"
  rm -rf "$home" && mkdir -p "$home"
  (cd "$WS_ROOT/lumen" && LUMEN_FONTS=bundled HOME="$home" LUMEN_HOME="$home" LUMEN_SEED_DATA=1 "$BIN" \
    --scene "$scene" --snap "$OUT/$name.png" --size "$size" --scale 2 >/dev/null)
  printf 'wrote %s\n' "$OUT/$name.png"
}

# frames WIDTHxHEIGHT NAME[:SCENE]...
frames() {
  size="$1"
  shift
  in_batches capture "$@"
}

# name[:scene] per logical frame size.
frames 1512x948 \
  frame-home:home frame-settings:settings frame-light-settings:light-settings frame-nested:nested
frames 1568x1005 \
  home-dark:home dictation-dark:dictation settings-dark:settings settings-light:light-settings \
  shortcuts-dark:shortcuts shortcuts-recording-dark:shortcuts-recording \
  inbox-dark:inbox-populated toasts-dark:toasts nested-dark:nested nested-light \
  quick-picker-dark:quick viewer-dark:viewer viewer-large-dark:viewer-large \
  editor-folds-dark:editor-folds editor-tabs-dark:editor-tabs editor-split-dark:editor-split \
  editor-symbols-dark:editor-symbols editor-table-dark:editor-table editor-jpeg-dark:editor-jpeg \
  editor-webp-dark:editor-webp viewer-image-anim-dark:viewer-image-anim \
  viewer-image-apng-dark:viewer-image-apng editor-sticky-dark:editor-sticky \
  editor-find-cursors-dark:editor-find-cursors editor-box-dark:editor-box \
  viewer-preview-dark:viewer-preview terminal-empty-dark:terminal-empty context-menu-dark:context \
  worker-sheet-dark:worker scm-panel-dark:scm scm-light scm-menu-dark:scm-menu \
  scm-base-dark:scm-base scm-confirm-dark:scm-confirm scm-diff-split-dark:scm-diff-split \
  scm-diff-inline-dark:scm-diff-inline scm-diff-note-dark:scm-diff-note search-dark:search \
  settings-search-dark:settings-search settings-agent-dark:settings-agent \
  settings-dictation-dark:settings-dictation settings-mcp-dark:settings-mcp \
  settings-mobile-dark:settings-mobile settings-privacy-dark:settings-privacy \
  settings-korean-dark:settings-korean workspaces-dark:workspaces workspaces-light \
  workspaces-search-empty-dark:workspaces-search-empty \
  workspaces-search-empty-light:light-workspaces-search-empty workspaces-search-empty-ko \
  sidebar-search-hover-dark:sidebar-search-hover new-workspace-dark:new-workspace \
  workspace-board-dark:workspace-board cleanup-dark:cleanup cleanup-confirm-dark:cleanup-confirm \
  quick-commands-dark:quick-commands quick-menu-dark:quick-menu ports-dark:ports \
  status-segments-dark:status-segments app-menu-dark:app-menu \
  app-menu-recent-dark:app-menu-recent about-dialog-dark:about-dialog glass-dark:glass \
  glass-light settings-menu-bar-dark:settings-menu-bar \
  settings-translucency-dark:settings-translucency browser-live-dark:browser-live \
  browser-error-dark:browser-error browser-history-dark:browser-history \
  browser-newtab-dark:browser-newtab home-light:light inbox-light:light-inbox \
  toasts-light:light-toasts quick-picker-light:light-quick viewer-light:light-viewer \
  shortcuts-light:light-shortcuts settings-search-light:light-settings-search \
  settings-agent-light:light-settings-agent settings-dictation-light:light-settings-dictation \
  settings-mcp-light:light-settings-mcp settings-mobile-light:light-settings-mobile \
  settings-privacy-light:light-settings-privacy settings-korean-light:light-settings-korean \
  context-menu-light:light-context context-panel-dark:context-panel \
  worker-sheet-light:light-worker approval-diff-dark:approval-diff approval-light:light-approval \
  scm-menu-light:light-scm-menu scm-confirm-light:light-scm-confirm \
  scm-diff-split-light:light-scm-diff-split search-light:light-search \
  new-workspace-light:light-new-workspace workspace-board-light:light-workspace-board \
  cleanup-light:light-cleanup cleanup-confirm-light:light-cleanup-confirm \
  quick-commands-light:light-quick-commands ports-light:light-ports \
  onboarding-light:light-onboarding notes-light:light-notes about-light:light-about \
  stats-dark:stats history-dark:history artifacts-dark:artifacts skills-dark:skills \
  settings-accounts-dark:settings-accounts slash-popup-dark:slash-popup \
  chat-empty-dark:chat-empty chat-rich-dark:chat-rich chat-busy-dark:chat-busy \
  shortcuts-sheet-dark:shortcuts-sheet shortcuts-sheet-light:light-shortcuts-sheet \
  whats-new-dark:whats-new update-dialog-dark:update-dialog trust-dialog-dark:trust-dialog \
  confirm-delete-dark:confirm-delete confirm-rename-dark:confirm-rename \
  export-dialog-dark:export-dialog notification-setup-dark:notification-setup \
  large-paste-dark:large-paste new-tab-menu-dark:new-tab-menu \
  sidebar-collapsed-dark:sidebar-collapsed usage-popover-dark:usage-popover sidebar-light \
  sidebar-ko
frames 900x640 \
  home-900:home settings-900:settings settings-narrow-nav-900:settings-narrow-nav \
  workspaces-900:workspaces workspace-board-900:workspace-board quick-picker-900:quick \
  new-workspace-900:new-workspace cleanup-900:cleanup ports-900:ports
frames 700x640 \
  home-700:home settings-700:settings settings-mcp-700:settings-mcp shortcuts-700:shortcuts \
  inbox-700:inbox-populated quick-picker-700:quick viewer-700:viewer search-700:search \
  workspaces-700:workspaces new-workspace-700:new-workspace cleanup-700:cleanup \
  cleanup-confirm-700:cleanup-confirm quick-commands-700:quick-commands ports-700:ports \
  onboarding-700:onboarding sidebar-700:workspaces
frames 2400x1200 \
  home-wide:home settings-wide:settings scm-panel-wide:scm

# trial
