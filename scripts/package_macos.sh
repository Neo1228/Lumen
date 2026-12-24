#!/usr/bin/env bash
# Build a macOS Lumen.app bundle, ad-hoc sign it and create a DMG.
#
#   scripts/package_macos.sh
#
# Env:
#   OFFLINE=1          add --offline to cargo
#   REPRODUCIBLE=0     disable remap-path-prefix / CARGO_INCREMENTAL=0 (default: 1)
#   SKIP_BUILD=1       use an existing binary (BINARY=path)
#   CODESIGN_IDENTITY  signing identity (default: "-", ad-hoc); a Developer ID
#                      identity signs with hardened runtime and a secure timestamp
#   SKIP_CODESIGN=1    do not sign
#   SKIP_DMG=1         leave the .app without a DMG
#   BUILD_NUMBER       CFBundleVersion (default: the dotted numeric release version)
#   UNIVERSAL=1        build and merge arm64 + x86_64 into a universal binary with lipo
#
# Output: target/release/bundle/osx/Lumen.app and Lumen-<version>.dmg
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
  echo "package_macos: invalid workspace version '$VERSION'" >&2
  exit 2
fi
BUILD_NUMBER="${BUILD_NUMBER:-$(printf '%s' "$VERSION" | sed -E 's/[^0-9]+/./g; s/^\.+//; s/\.+$//')}"
if [[ ! "$BUILD_NUMBER" =~ ^[0-9]+(\.[0-9]+)*$ ]]; then
  echo "package_macos: BUILD_NUMBER must be dotted numbers, got '$BUILD_NUMBER'" >&2
  exit 2
fi

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
if [ "${SKIP_BUILD:-0}" = 1 ]; then
  BINARY="${BINARY:-$TARGET_DIR/release/lumen}"
else
  if [ "${REPRODUCIBLE:-1}" = 1 ]; then
    export CARGO_INCREMENTAL=0
    export ZERO_AR_DATE=1
    REMAP="--remap-path-prefix=$ROOT=/lumen"
    if [ -n "${CARGO_HOME:-}" ]; then
      REMAP="$REMAP --remap-path-prefix=$CARGO_HOME=/cargo"
    elif [ -n "${HOME:-}" ]; then
      REMAP="$REMAP --remap-path-prefix=$HOME/.cargo=/cargo"
    fi
    export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }$REMAP"
  fi
  BUILD_FLAGS=(--release --locked -p lumen)
  [ "${OFFLINE:-0}" = 1 ] && BUILD_FLAGS+=(--offline)
  if [ "${UNIVERSAL:-0}" = 1 ]; then
    if ! command -v lipo >/dev/null 2>&1; then
      echo "package_macos: lipo (macOS) is required for UNIVERSAL=1" >&2
      exit 1
    fi
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
      cargo build "${BUILD_FLAGS[@]}" --target "$target"
    done
    UNIVERSAL_DIR="$TARGET_DIR/universal-apple-darwin/release"
    mkdir -p "$UNIVERSAL_DIR"
    BINARY="$UNIVERSAL_DIR/lumen"
    lipo -create \
      "$TARGET_DIR/aarch64-apple-darwin/release/lumen" \
      "$TARGET_DIR/x86_64-apple-darwin/release/lumen" \
      -output "$BINARY"
    chmod 755 "$BINARY"
  else
    cargo build "${BUILD_FLAGS[@]}"
    BINARY="$TARGET_DIR/release/lumen"
  fi
fi
if [ ! -x "$BINARY" ]; then
  echo "package_macos: binary not found or not executable: $BINARY" >&2
  exit 1
fi

if ! command -v sips >/dev/null 2>&1 || ! command -v iconutil >/dev/null 2>&1; then
  echo "package_macos: sips and iconutil (macOS) are required to build Lumen.icns" >&2
  exit 1
fi

BUNDLE_DIR="${BUNDLE_DIR:-$TARGET_DIR/release/bundle/osx}"
APP="$BUNDLE_DIR/Lumen.app"
ICON_SRC="$ROOT/assets/lumen-app-icon-1024.png"
if [ ! -f "$ICON_SRC" ]; then
  echo "package_macos: missing app icon: $ICON_SRC" >&2
  exit 1
fi

rm -rf "$APP" "$BUNDLE_DIR/Lumen.iconset"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$BUNDLE_DIR/Lumen.iconset"
install -m 755 "$BINARY" "$APP/Contents/MacOS/lumen"
mkdir -p "$APP/Contents/Resources/bin"
ln -sfn ../../MacOS/lumen "$APP/Contents/Resources/bin/lumen"

ICONSET="$BUNDLE_DIR/Lumen.iconset"
for spec in "16 16x16" "32 16x16@2x" "32 32x32" "64 32x32@2x" "128 128x128" \
            "256 128x128@2x" "256 256x256" "512 256x256@2x" "512 512x512" "1024 512x512@2x"; do
  set -- $spec
  sips -z "$1" "$1" "$ICON_SRC" --out "$ICONSET/icon_$2.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/Lumen.icns"
rm -rf "$ICONSET"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>Lumen</string>
  <key>CFBundleExecutable</key>
  <string>lumen</string>
  <key>CFBundleIconFile</key>
  <string>Lumen</string>
  <key>CFBundleIdentifier</key>
  <string>com.lumen.lumen</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>Lumen</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>$VERSION</string>
  <key>CFBundleVersion</key>
  <string>$BUILD_NUMBER</string>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key>
      <string>Lumen Markdown and tabular document</string>
      <key>CFBundleTypeRole</key>
      <string>Editor</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>CFBundleTypeExtensions</key>
      <array>
        <string>md</string>
        <string>markdown</string>
        <string>mdx</string>
        <string>csv</string>
        <string>tsv</string>
      </array>
      <key>LSItemContentTypes</key>
      <array>
        <string>net.daringfireball.markdown</string>
        <string>public.comma-separated-values-text</string>
        <string>public.tab-separated-values-text</string>
      </array>
    </dict>
  </array>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key>
      <string>com.lumen.lumen</string>
      <key>CFBundleURLSchemes</key>
      <array>
        <string>lumen</string>
      </array>
      <key>CFBundleTypeRole</key>
      <string>Viewer</string>
    </dict>
  </array>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.developer-tools</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.4</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSMicrophoneUsageDescription</key>
  <string>Lumen records the microphone only while you dictate.</string>
  <key>NSPrincipalClass</key>
  <string>NSApplication</string>
</dict>
</plist>
PLIST
printf 'APPL????' > "$APP/Contents/PkgInfo"
printf '%s\n%s\n' "$VERSION" "$BUILD_NUMBER" > "$APP/Contents/Resources/version.txt"
mkdir -p "$APP/Contents/Resources/licenses/fonts"
install -m 644 "$ROOT/LICENSE-APACHE" "$ROOT/LICENSE-MIT" "$APP/Contents/Resources/licenses/"
for license in "$ROOT"/assets/fonts/*OFL.txt "$ROOT"/assets/fonts/*LICENSE*.txt; do
  if [ -f "$license" ]; then install -m 644 "$license" "$APP/Contents/Resources/licenses/fonts/"; fi
done

if command -v plutil >/dev/null 2>&1; then
  plutil -lint "$APP/Contents/Info.plist" >/dev/null
fi

if [ "${SKIP_CODESIGN:-0}" != 1 ]; then
  IDENTITY="${CODESIGN_IDENTITY:--}"
  if [ "$IDENTITY" = "-" ]; then
    codesign --force --sign "$IDENTITY" --timestamp=none "$APP"
  else
    ENTITLEMENTS="$BUNDLE_DIR/Lumen.entitlements"
    cat > "$ENTITLEMENTS" <<ENTS
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>com.apple.security.app-sandbox</key>
  <false/>
  <key>com.apple.security.network.client</key>
  <true/>
  <key>com.apple.security.network.server</key>
  <true/>
  <key>com.apple.security.device.audio-input</key>
  <true/>
</dict>
</plist>
ENTS
    if grep -o '<key>[^<]*</key>' "$ENTITLEMENTS" | sort | uniq -d | grep -q .; then
      echo "package_macos: duplicate key in entitlements" >&2
      exit 1
    fi
    if command -v plutil >/dev/null 2>&1; then
      plutil -lint "$ENTITLEMENTS" >/dev/null
    fi
    codesign --force --options runtime --entitlements "$ENTITLEMENTS" --timestamp --sign "$IDENTITY" "$APP"
  fi
  codesign --verify --strict "$APP"
fi

if [ "${SKIP_DMG:-0}" != 1 ]; then
  if ! command -v hdiutil >/dev/null 2>&1; then
    echo "package_macos: hdiutil (macOS) is required; set SKIP_DMG=1 to skip" >&2
    exit 1
  fi
  DMG="$BUNDLE_DIR/Lumen-$VERSION.dmg"
  DMG_STAGE="$BUNDLE_DIR/dmg-stage"
  rm -rf "$DMG_STAGE"
  rm -f "$DMG"
  mkdir -p "$DMG_STAGE"
  cp -R "$APP" "$DMG_STAGE/Lumen.app"
  ln -s /Applications "$DMG_STAGE/Applications"
  hdiutil create -quiet -volname "Lumen $VERSION" -srcfolder "$DMG_STAGE" -ov -format ULFO "$DMG"
  rm -rf "$DMG_STAGE"
  echo "built $APP and $DMG"
else
  echo "built $APP"
fi
