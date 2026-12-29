#!/usr/bin/env bash
# Verify every assets/icons/*.svg is byte-identical to lucide-static and every
# assets/brand-icons/*.svg to @lobehub/icons-static-svg (MIT), at the versions below.
# Usage: scripts/verify_icons.sh [--fix]   (needs network; caches under $TMPDIR)
set -uo pipefail
VERSION=0.577.0
BRAND_VERSION=1.107.0
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
fix=0; [ "${1:-}" = "--fix" ] && fix=1
bad=0

# verify DIR PACKAGE@VERSION
verify() {
  local cache="${TMPDIR:-/tmp}/icons-${2##*/}" f name ref
  mkdir -p "$cache"
  for f in "$ROOT/$1"/*.svg; do
    name="$(basename "$f")"
    ref="$cache/$name"
    [ -s "$ref" ] || curl -fsSL -m 30 "https://unpkg.com/$2/icons/$name" -o "$ref" ||
      { echo "MISSING upstream: $1/$name"; rm -f "$ref"; bad=1; continue; }
    cmp -s "$f" "$ref" && continue
    echo "DIFF: $1/$name"; bad=1
    [ $fix -eq 0 ] || { cp "$ref" "$f" && echo "  fixed"; }
  done
}

verify assets/icons "lucide-static@$VERSION"
verify assets/brand-icons "@lobehub/icons-static-svg@$BRAND_VERSION"
[ $bad -eq 0 ] && echo "all icons match lucide-static@$VERSION and lobehub icons@$BRAND_VERSION"
exit $bad
