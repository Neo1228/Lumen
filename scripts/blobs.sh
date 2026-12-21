#!/usr/bin/env bash
# Re-rasterize the character SVG set into the embedded 256px PNGs in assets/blobs/png.
# Source SVGs are user-provided (assets/blobs/blob-NN.svg); rsvg-convert is a build-time
# generator only, the app embeds the committed PNGs and needs no runtime SVG gradients.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
command -v rsvg-convert >/dev/null || { echo "rsvg-convert is required" >&2; exit 1; }
mkdir -p "$ROOT/assets/blobs/png"
for svg in "$ROOT"/assets/blobs/blob-*.svg; do
  name="$(basename "$svg" .svg)"
  rsvg-convert -w 256 -h 256 -o "$ROOT/assets/blobs/png/$name.png" "$svg"
done
