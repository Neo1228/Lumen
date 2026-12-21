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

CARGO="${CARGO:-$ROOT/.local/toolchain/bin/cargo}"
if [ ! -x "$CARGO" ]; then
  CARGO="$(command -v cargo)"
fi
export CARGO_HOME="${CARGO_HOME:-$ROOT/.local/cargo}"

"$CARGO" build --offline -q -p lumen
# `cargo build` honours CARGO_TARGET_DIR: look for the binary where it was built.
TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
BIN="$TARGET/debug/lumen"
OUT="${1:-$TARGET/capture}"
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
  local name="$1" scene="$2" size="$3" scale="${4:-2}"
  local home="$WS_ROOT/home-$name"
  rm -rf "$home" && mkdir -p "$home"
  (cd "$WS_ROOT/lumen" && LUMEN_FONTS=bundled HOME="$home" LUMEN_HOME="$home" LUMEN_SEED_DATA=1 "$BIN" \
    --scene "$scene" --snap "$OUT/$name.png" --size "$size" --scale "$scale" >/dev/null)
  printf 'wrote %s\n' "$OUT/$name.png"
}

# Compact logical frame (3024x1896 output at 2x).
capture frame-home              home  1512x948
capture frame-settings          settings  1512x948
capture frame-light-settings    light-settings 1512x948
capture frame-nested            nested 1512x948

# Product default frame at 2x for README/QA.
capture home-dark                home  1568x1005
capture dictation-dark           dictation 1568x1005
capture settings-dark            settings 1568x1005
capture settings-light           light-settings 1568x1005
capture shortcuts-dark           shortcuts 1568x1005
capture shortcuts-recording-dark shortcuts-recording 1568x1005
capture inbox-dark               inbox-populated 1568x1005
capture tour-dark                tour 1568x1005
capture toasts-dark              toasts 1568x1005
capture nested-dark              nested 1568x1005
capture nested-light             nested-light 1568x1005
capture quick-picker-dark        quick 1568x1005
capture viewer-dark              viewer 1568x1005
# 20,000 wrapped lines scrolled to line 15,000: virtualized rows and the scrollbar thumb at 2x.
capture viewer-large-dark        viewer-large 1568x1005
capture editor-folds-dark        editor-folds 1568x1005
capture editor-tabs-dark         editor-tabs 1568x1005
capture editor-split-dark        editor-split 1568x1005
capture editor-symbols-dark      editor-symbols 1568x1005
capture editor-table-dark        editor-table 1568x1005
capture editor-jpeg-dark         editor-jpeg 1568x1005
capture editor-webp-dark         editor-webp 1568x1005
capture viewer-image-anim-dark   viewer-image-anim 1568x1005
capture viewer-image-apng-dark   viewer-image-apng 1568x1005
capture editor-sticky-dark       editor-sticky 1568x1005
capture editor-find-cursors-dark editor-find-cursors 1568x1005
capture editor-box-dark          editor-box 1568x1005
capture viewer-preview-dark      viewer-preview 1568x1005
capture terminal-empty-dark      terminal-empty 1568x1005
capture context-menu-dark        context 1568x1005
capture worker-sheet-dark        worker 1568x1005
# Source Control tab and diff viewer (deterministic data, no repository read).
capture scm-panel-dark           scm 1568x1005
capture scm-light                scm-light 1568x1005
capture scm-menu-dark            scm-menu 1568x1005
capture scm-base-dark            scm-base 1568x1005
capture scm-confirm-dark         scm-confirm 1568x1005
capture scm-diff-split-dark      scm-diff-split 1568x1005
capture scm-diff-inline-dark     scm-diff-inline 1568x1005
capture scm-diff-note-dark       scm-diff-note 1568x1005
# Workspace search panel (deterministic results, replace preview and undo).
capture search-dark              search 1568x1005
capture home-900                 home  900x640
capture settings-900             settings 900x640
capture settings-search-dark     settings-search 1568x1005
capture settings-agent-dark      settings-agent 1568x1005
capture settings-dictation-dark  settings-dictation 1568x1005
capture settings-mcp-dark        settings-mcp 1568x1005
capture settings-mobile-dark     settings-mobile 1568x1005
capture settings-privacy-dark    settings-privacy 1568x1005
capture settings-korean-dark     settings-korean 1568x1005
capture settings-narrow-nav-900  settings-narrow-nav 900x640
# Workspace list, dialogs, quick commands, ports and status segments.
capture workspaces-dark          workspaces 1568x1005
capture workspaces-light         workspaces-light 1568x1005
capture workspaces-search-empty-dark workspaces-search-empty 1568x1005
capture workspaces-search-empty-light light-workspaces-search-empty 1568x1005
capture workspaces-search-empty-ko workspaces-search-empty-ko 1568x1005
capture sidebar-search-hover-dark sidebar-search-hover 1568x1005
capture workspaces-900           workspaces 900x640
capture new-workspace-dark       new-workspace 1568x1005
capture workspace-board-dark     workspace-board 1568x1005
capture workspace-board-900      workspace-board 900x640
capture cleanup-dark             cleanup 1568x1005
capture cleanup-confirm-dark     cleanup-confirm 1568x1005
capture quick-commands-dark      quick-commands 1568x1005
capture quick-menu-dark          quick-menu 1568x1005
capture ports-dark               ports 1568x1005
capture status-segments-dark     status-segments 1568x1005
capture app-menu-dark            app-menu 1568x1005
capture app-menu-recent-dark     app-menu-recent 1568x1005
capture about-dialog-dark        about-dialog 1568x1005
# Window translucency (PNG keeps alpha; `scripts/glass_preview.py` composites it over a wallpaper) and the menu bar placement rows.
capture glass-dark               glass 1568x1005
capture glass-light              glass-light 1568x1005
capture settings-menu-bar-dark   settings-menu-bar 1568x1005
capture settings-translucency-dark settings-translucency 1568x1005
capture browser-live-dark        browser-live 1568x1005
capture browser-error-dark       browser-error 1568x1005
capture browser-history-dark     browser-history 1568x1005
capture browser-newtab-dark      browser-newtab 1568x1005

# Light-theme counterparts, same frame as the dark captures above.
capture home-light               light 1568x1005
capture inbox-light              light-inbox 1568x1005
capture toasts-light             light-toasts 1568x1005
capture quick-picker-light       light-quick 1568x1005
capture viewer-light             light-viewer 1568x1005
capture shortcuts-light          light-shortcuts 1568x1005
capture settings-search-light    light-settings-search 1568x1005
capture settings-agent-light     light-settings-agent 1568x1005
capture settings-dictation-light light-settings-dictation 1568x1005
capture settings-mcp-light       light-settings-mcp 1568x1005
capture settings-mobile-light    light-settings-mobile 1568x1005
capture settings-privacy-light   light-settings-privacy 1568x1005
capture settings-korean-light    light-settings-korean 1568x1005
capture context-menu-light       light-context 1568x1005
capture context-panel-dark       context-panel 1568x1005
capture worker-sheet-light       light-worker 1568x1005
capture approval-diff-dark      approval-diff 1568x1005
capture approval-light           light-approval 1568x1005
capture scm-menu-light           light-scm-menu 1568x1005
capture scm-confirm-light        light-scm-confirm 1568x1005
capture scm-diff-split-light     light-scm-diff-split 1568x1005
capture search-light             light-search 1568x1005
capture new-workspace-light      light-new-workspace 1568x1005
capture workspace-board-light    light-workspace-board 1568x1005
capture cleanup-light            light-cleanup 1568x1005
capture cleanup-confirm-light    light-cleanup-confirm 1568x1005
capture quick-commands-light     light-quick-commands 1568x1005
capture ports-light              light-ports 1568x1005
capture onboarding-light         light-onboarding 1568x1005
capture notes-light              light-notes 1568x1005
capture about-light              light-about 1568x1005
# Narrow widths: 700 (overflow stress) and 900 (minimum window width).
capture home-700                 home 700x640
capture settings-700             settings 700x640
capture settings-mcp-700         settings-mcp 700x640
capture shortcuts-700            shortcuts 700x640
capture inbox-700                inbox-populated 700x640
capture quick-picker-700         quick 700x640
capture viewer-700               viewer 700x640
capture search-700               search 700x640
capture workspaces-700           workspaces 700x640
capture new-workspace-700        new-workspace 700x640
capture cleanup-700              cleanup 700x640
capture cleanup-confirm-700      cleanup-confirm 700x640
capture quick-commands-700       quick-commands 700x640
capture ports-700                ports 700x640
capture onboarding-700           onboarding 700x640
capture quick-picker-900         quick 900x640
capture new-workspace-900        new-workspace 900x640
capture cleanup-900              cleanup 900x640
capture ports-900                ports 900x640
# Very wide frame: content columns stay capped instead of stretching.
capture home-wide                home 2400x1200
capture settings-wide            settings 2400x1200
capture scm-panel-wide           scm 2400x1200
# Insights pages: usage and cost, session history, artifacts, skills and account profiles.
capture stats-dark               stats 1568x1005
capture history-dark             history 1568x1005
capture artifacts-dark           artifacts 1568x1005
capture skills-dark              skills 1568x1005
capture settings-accounts-dark   settings-accounts 1568x1005
capture slash-popup-dark         slash-popup 1568x1005
capture chat-empty-dark            chat-empty 1568x1005
capture chat-rich-dark             chat-rich 1568x1005
capture chat-busy-dark             chat-busy 1568x1005

# Product dialogs: shortcut sheet, what's new, update, trust, confirmations, export,
# notification setup, large paste and the feature gallery.
capture shortcuts-sheet-dark     shortcuts-sheet 1568x1005
capture shortcuts-sheet-light    light-shortcuts-sheet 1568x1005
capture whats-new-dark           whats-new 1568x1005
capture update-dialog-dark       update-dialog 1568x1005
capture trust-dialog-dark        trust-dialog 1568x1005
capture confirm-delete-dark      confirm-delete 1568x1005
capture confirm-rename-dark      confirm-rename 1568x1005
capture export-dialog-dark       export-dialog 1568x1005
capture notification-setup-dark  notification-setup 1568x1005
capture large-paste-dark         large-paste 1568x1005
capture feature-wall-dark        feature-wall 1568x1005
capture feature-wall-light       light-feature-wall 1568x1005

# Shell feature states: new-tab menu, folded sidebar sections and the usage popover.
capture new-tab-menu-dark       new-tab-menu 1568x1005
capture sidebar-collapsed-dark  sidebar-collapsed 1568x1005
capture usage-popover-dark      usage-popover 1568x1005
capture sidebar-light          sidebar-light 1568x1005
capture sidebar-ko             sidebar-ko 1568x1005
capture sidebar-700            workspaces 700x640
