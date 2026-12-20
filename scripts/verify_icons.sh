#!/usr/bin/env bash
# Verify every assets/icons/*.svg is byte-identical to lucide-static@VERSION and every
# assets/brand-icons/*.svg to @lobehub/icons-static-svg@BRAND_ICONS_VERSION.
# Usage: scripts/verify_icons.sh [--fix]   (needs network; caches under $TMPDIR)
set -uo pipefail
VERSION="${LUCIDE_VERSION:-0.577.0}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CACHE="${TMPDIR:-/tmp}/lucide-static-$VERSION"
mkdir -p "$CACHE"
fix=0; [ "${1:-}" = "--fix" ] && fix=1
bad=0
for f in "$ROOT"/assets/icons/*.svg; do
  name="$(basename "$f")"
  ref="$CACHE/$name"
  [ -s "$ref" ] || curl -fsS -m 30 "https://unpkg.com/lucide-static@$VERSION/icons/$name" -o "$ref" || { echo "MISSING upstream: $name"; rm -f "$ref"; bad=1; continue; }
  if [ "$(shasum -a 256 <"$f" | cut -d' ' -f1)" != "$(shasum -a 256 <"$ref" | cut -d' ' -f1)" ]; then
    echo "DIFF: $name"; bad=1
    [ $fix -eq 1 ] && cp "$ref" "$f" && echo "  fixed"
  fi
done
# Brand marks: assets/brand-icons/*.svg must match @lobehub/icons-static-svg@BRAND_VERSION (MIT).
BRAND_VERSION="${BRAND_ICONS_VERSION:-1.107.0}"
BRAND_CACHE="${TMPDIR:-/tmp}/lobehub-icons-$BRAND_VERSION"
mkdir -p "$BRAND_CACHE"
for f in "$ROOT"/assets/brand-icons/*.svg; do
  name="$(basename "$f")"
  ref="$BRAND_CACHE/$name"
  [ -s "$ref" ] || curl -fsSL -m 30 "https://unpkg.com/@lobehub/icons-static-svg@$BRAND_VERSION/icons/$name" -o "$ref" || { echo "MISSING upstream brand icon: $name"; rm -f "$ref"; bad=1; continue; }
  if [ "$(shasum -a 256 <"$f" | cut -d' ' -f1)" != "$(shasum -a 256 <"$ref" | cut -d' ' -f1)" ]; then
    echo "DIFF brand icon: $name"; bad=1
    [ $fix -eq 1 ] && cp "$ref" "$f" && echo "  fixed"
  fi
done
[ $bad -eq 0 ] && echo "all icons match lucide-static@$VERSION and lobehub icons@$BRAND_VERSION"
exit $bad
