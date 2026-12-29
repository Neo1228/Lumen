#!/usr/bin/env bash
# Copy the project licences and every bundled-asset notice into a package.
#
# Usage: scripts/install_notices.sh <destination-dir>
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEST="${1:?usage: install_notices.sh <destination-dir>}"

mkdir -p "$DEST/fonts" "$DEST/icons" "$DEST/brand-icons" "$DEST/brand-marks"
install -m 644 "$ROOT/LICENSE-APACHE" "$ROOT/LICENSE-MIT" "$DEST/"
install -m 644 "$ROOT"/assets/fonts/*.txt "$DEST/fonts/"
install -m 644 "$ROOT/assets/icons/LICENSE" "$DEST/icons/"
install -m 644 "$ROOT/assets/brand-icons/LICENSE" "$ROOT/assets/brand-icons/README.md" "$DEST/brand-icons/"
install -m 644 "$ROOT/assets/brand-marks/LICENSE-devicon" "$ROOT/assets/brand-marks/LICENSE-gitea" "$DEST/brand-marks/"
