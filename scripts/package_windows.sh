#!/usr/bin/env bash
# Stage a Windows release directory for Lumen. Run from Git Bash on Windows.
#
#   scripts/package_windows.sh
#
# Env:
#   OFFLINE=1       add --offline to cargo
#   SKIP_BUILD=1    use an existing binary (BINARY=path)
#
# Output: target/release/bundle/windows/Lumen/ (lumen.exe, lumen.png, version.txt)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if [ -x "$ROOT/.local/toolchain/bin/cargo" ]; then
  export PATH="$ROOT/.local/toolchain/bin:$ROOT/.local/cargo/bin:$PATH"
  export CARGO_HOME="${CARGO_HOME:-$ROOT/.local/cargo}"
fi

version_from_manifest() {
  awk '
    /^\[workspace\.package\]/ { inside = 1; next }
    /^\[/ { inside = 0 }
    inside && $1 == "version" {
      gsub(/"/, "", $3)
      print $3
      exit
    }
  ' "$ROOT/Cargo.toml"
}

VERSION="$(version_from_manifest)"
if [[ ! "$VERSION" =~ ^[0-9]+(\.[0-9]+){1,3}([-+][0-9A-Za-z.-]+)?$ ]]; then
  echo "package_windows: invalid workspace version '$VERSION'" >&2
  exit 2
fi

if [ "${SKIP_BUILD:-0}" = 1 ]; then
  BINARY="${BINARY:-$ROOT/target/release/lumen.exe}"
else
  BUILD_FLAGS=(--release --locked -p lumen)
  [ "${OFFLINE:-0}" = 1 ] && BUILD_FLAGS+=(--offline)
  cargo build "${BUILD_FLAGS[@]}"
  BINARY="$ROOT/target/release/lumen.exe"
fi
if [ ! -f "$BINARY" ]; then
  echo "package_windows: binary not found: $BINARY" >&2
  exit 1
fi

ICON_SRC="$ROOT/assets/lumen-app-icon-512.png"
if [ ! -f "$ICON_SRC" ]; then
  echo "package_windows: missing app icon: $ICON_SRC" >&2
  exit 1
fi

BUNDLE_DIR="${BUNDLE_DIR:-$ROOT/target/release/bundle/windows}"
STAGE="$BUNDLE_DIR/Lumen"
rm -rf "$STAGE"
mkdir -p "$STAGE"
cp "$BINARY" "$STAGE/lumen.exe"
cp "$ICON_SRC" "$STAGE/lumen.png"
printf '%s\n' "$VERSION" > "$STAGE/version.txt"
echo "built $STAGE"
