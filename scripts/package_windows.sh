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

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
if [ "${SKIP_BUILD:-0}" = 1 ]; then
  BINARY="${BINARY:-$TARGET_DIR/release/lumen.exe}"
else
  BUILD_FLAGS=(--release --locked -p lumen)
  [ "${OFFLINE:-0}" = 1 ] && BUILD_FLAGS+=(--offline)
  cargo build "${BUILD_FLAGS[@]}"
  BINARY="$TARGET_DIR/release/lumen.exe"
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

BUNDLE_DIR="${BUNDLE_DIR:-$TARGET_DIR/release/bundle/windows}"
STAGE="$BUNDLE_DIR/Lumen"
rm -rf "$STAGE"
mkdir -p "$STAGE"
cp "$BINARY" "$STAGE/lumen.exe"
cp "$ICON_SRC" "$STAGE/lumen.png"
printf '%s\n' "$VERSION" > "$STAGE/version.txt"
mkdir -p "$STAGE/licenses/fonts"
install -m 644 "$ROOT/LICENSE-APACHE" "$ROOT/LICENSE-MIT" "$STAGE/licenses/"
for license in "$ROOT"/assets/fonts/*OFL.txt "$ROOT"/assets/fonts/*LICENSE*.txt; do
  if [ -f "$license" ]; then install -m 644 "$license" "$STAGE/licenses/fonts/"; fi
done
cat > "$STAGE/lumen.cmd" <<'CMDSHIM'
@echo off
"%~dp0lumen.exe" %*
CMDSHIM
cat > "$STAGE/register-associations.ps1" <<'PS1'
# Additive per-user registration of Lumen's document associations and lumen:// protocol.
$ErrorActionPreference = 'Stop'
$prog = 'HKCU:\Software\Classes\Lumen.Document'
New-Item -Path $prog -Force | Out-Null
Set-ItemProperty -Path $prog -Name '(default)' -Value 'Lumen Document'
New-Item -Path "$prog\shell\open\command" -Force | Out-Null
$exe = Join-Path $PSScriptRoot 'lumen.exe'
Set-ItemProperty -Path "$prog\shell\open\command" -Name '(default)' -Value ('"' + $exe + '" "%1"')
foreach ($ext in '.md', '.markdown', '.mdx', '.csv', '.tsv') {
  $key = "HKCU:\Software\Classes\$ext\OpenWithProgids"
  New-Item -Path $key -Force | Out-Null
  Set-ItemProperty -Path $key -Name 'Lumen.Document' -Value ''
}
New-Item -Path 'HKCU:\Software\Classes\lumen' -Force | Out-Null
Set-ItemProperty -Path 'HKCU:\Software\Classes\lumen' -Name '(default)' -Value 'URL:Lumen Protocol'
Set-ItemProperty -Path 'HKCU:\Software\Classes\lumen' -Name 'URL Protocol' -Value ''
New-Item -Path 'HKCU:\Software\Classes\lumen\shell\open\command' -Force | Out-Null
Set-ItemProperty -Path 'HKCU:\Software\Classes\lumen\shell\open\command' -Name '(default)' -Value ('"' + $exe + '" "%1"')
PS1
cat > "$STAGE/unregister-associations.ps1" <<'PS1'
# Remove only what register-associations.ps1 added; other apps' associations stay.
$ErrorActionPreference = 'SilentlyContinue'
foreach ($ext in '.md', '.markdown', '.mdx', '.csv', '.tsv') {
  $key = "HKCU:\Software\Classes\$ext\OpenWithProgids"
  Remove-ItemProperty -Path $key -Name 'Lumen.Document'
}
Remove-Item -Path 'HKCU:\Software\Classes\Lumen.Document' -Recurse -Force
Remove-Item -Path 'HKCU:\Software\Classes\lumen' -Recurse -Force
PS1
echo "built $STAGE"
