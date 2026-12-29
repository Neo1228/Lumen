#!/usr/bin/env bash
# Prepare release files for the in-app updater: an updater payload for the macOS bundle, a
# SHA256SUMS file over every artifact in a directory and, when LUMEN_UPDATE_KEY names a key made
# by `lumen update keygen`, a detached signature SHA256SUMS.minisig (verified by the app).
#
# Usage: scripts/release_checksums.sh <artifact-dir> [version]
#   <artifact-dir>  holds Lumen-<version>.dmg, Lumen-<arch>-<version>.AppImage, .tar.gz, .zip ...
#   MACOS_APP       path of Lumen.app to pack as Lumen-<version>-macos-<arch>.app.tar.gz (optional)
#   LUMEN_BIN       lumen binary used to sign (default: target/release/lumen)
set -euo pipefail

DIR="${1:?usage: release_checksums.sh <artifact-dir> [version]}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=scripts/lib.sh
. "$ROOT/scripts/lib.sh"
VERSION="${2:-$(workspace_version)}"
ARCH="$(uname -m)"
[ "$ARCH" = arm64 ] && ARCH=aarch64

if [ -n "${MACOS_APP:-}" ]; then
  NAME="Lumen-$VERSION-macos-$ARCH.app.tar.gz"
  COPYFILE_DISABLE=1 tar -czf "$DIR/$NAME" -C "$(dirname "$MACOS_APP")" "$(basename "$MACOS_APP")"
  echo "packed $DIR/$NAME"
fi

cd "$DIR"
rm -f SHA256SUMS SHA256SUMS.minisig
if command -v sha256sum >/dev/null 2>&1; then SUM=(sha256sum); else SUM=(shasum -a 256); fi
files=()
for file in *; do
  case "$file" in SHA256SUMS | SHA256SUMS.minisig | *.part) ;; *) files+=("$file") ;; esac
done
"${SUM[@]}" "${files[@]}" > SHA256SUMS
echo "wrote $DIR/SHA256SUMS"

if [ -n "${LUMEN_UPDATE_KEY:-}" ]; then
  BIN="${LUMEN_BIN:-${CARGO_TARGET_DIR:-$ROOT/target}/release/lumen}"
  KEY_FILE="$LUMEN_UPDATE_KEY"
  if [ ! -f "$KEY_FILE" ]; then
    KEY_FILE="$(mktemp)"
    printf '%s\n' "$LUMEN_UPDATE_KEY" > "$KEY_FILE"
    chmod 600 "$KEY_FILE"
    trap 'rm -f "$KEY_FILE"' EXIT
  fi
  "$BIN" update sign --key "$KEY_FILE" --comment "version:$VERSION" SHA256SUMS
  echo "signed SHA256SUMS"
else
  echo "LUMEN_UPDATE_KEY is not set: SHA256SUMS is unsigned. Apps refuse to install such a release unless the user opted in to unsigned updates." >&2
  if [ "${LUMEN_REQUIRE_SIGNED_RELEASE:-}" = 1 ]; then
    exit 1
  fi
fi
