#!/usr/bin/env bash
# Build a Linux AppDir skeleton for Lumen and (when appimagetool is installed) an AppImage.
#
#   scripts/package_linux.sh
#
# Env:
#   OFFLINE=1          add --offline to cargo
#   REPRODUCIBLE=0     disable remap-path-prefix / CARGO_INCREMENTAL=0 (default: 1)
#   SKIP_BUILD=1       use an existing binary (BINARY=path)
#   APPIMAGE_TOOL      path to appimagetool (default: `appimagetool` on PATH, if any)
#   APPIMAGE_EXTRACT_AND_RUN=1  run an appimagetool AppImage without FUSE
#   SKIP_APPIMAGE=1    stop after the AppDir skeleton and archive/deb
#   SKIP_DEB=1         do not build a .deb even when dpkg-deb is available
#
# Output: target/release/bundle/linux/Lumen.AppDir/, Lumen-<arch>-<version>.tar.gz,
#         Lumen-<arch>-<version>.desktop, Lumen-<arch>-<version>.deb (with dpkg-deb)
#         and Lumen-<arch>-<version>.AppImage (with appimagetool)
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
  echo "package_linux: invalid workspace version '$VERSION'" >&2
  exit 2
fi

if [ "${SKIP_BUILD:-0}" = 1 ]; then
  BINARY="${BINARY:-$ROOT/target/release/lumen}"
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
  cargo build "${BUILD_FLAGS[@]}"
  BINARY="$ROOT/target/release/lumen"
fi
if [ ! -x "$BINARY" ]; then
  echo "package_linux: binary not found or not executable: $BINARY" >&2
  exit 1
fi

ICON_SRC="$ROOT/assets/lumen-app-icon-512.png"
if [ ! -f "$ICON_SRC" ]; then
  echo "package_linux: missing app icon: $ICON_SRC" >&2
  exit 1
fi

BUNDLE_DIR="${BUNDLE_DIR:-$ROOT/target/release/bundle/linux}"
APPDIR="$BUNDLE_DIR/Lumen.AppDir"
ARCH="${ARCH:-$(uname -m)}"

rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" \
  "$APPDIR/usr/share/icons/hicolor/512x512/apps" "$APPDIR/usr/share/lumen"
install -m 755 "$BINARY" "$APPDIR/usr/bin/lumen"
install -m 644 "$ICON_SRC" "$APPDIR/usr/share/icons/hicolor/512x512/apps/lumen.png"
install -m 644 "$ICON_SRC" "$APPDIR/lumen.png"
printf '%s\n' "$VERSION" > "$APPDIR/usr/share/lumen/version.txt"

cat > "$APPDIR/lumen.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Lumen
GenericName=IDE
Comment=Native coding-agent workspace
Keywords=IDE;agent;agents;AI;coding;terminal;git;worktree;
Exec=lumen %F
Icon=lumen
Terminal=false
Categories=Development;IDE;TextEditor;
MimeType=inode/directory;x-scheme-handler/lumen;
StartupWMClass=lumen
X-AppVersion=$VERSION
DESKTOP
install -m 644 "$APPDIR/lumen.desktop" "$APPDIR/usr/share/applications/lumen.desktop"

cat > "$APPDIR/AppRun" <<'APPRUN'
#!/bin/sh
set -eu
HERE="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
exec "$HERE/usr/bin/lumen" "$@"
APPRUN
chmod 755 "$APPDIR/AppRun"

TARBALL="$BUNDLE_DIR/Lumen-$ARCH-$VERSION.tar.gz"
DESKTOP_OUT="$BUNDLE_DIR/Lumen-$ARCH-$VERSION.desktop"
rm -f "$TARBALL" "$DESKTOP_OUT"
COPYFILE_DISABLE=1 tar -czf "$TARBALL" -C "$BUNDLE_DIR" Lumen.AppDir
cp "$APPDIR/lumen.desktop" "$DESKTOP_OUT"

DEB_OUT=""
if [ "${SKIP_DEB:-0}" != 1 ]; then
  if command -v dpkg-deb >/dev/null 2>&1; then
    case "$ARCH" in
      x86_64|amd64) DEB_ARCH="amd64" ;;
      aarch64|arm64) DEB_ARCH="arm64" ;;
      *) DEB_ARCH="$ARCH" ;;
    esac
    DEB_ROOT="$BUNDLE_DIR/deb-root"
    DEB_OUT="$BUNDLE_DIR/Lumen-$ARCH-$VERSION.deb"
    rm -rf "$DEB_ROOT" "$DEB_OUT"
    mkdir -p "$DEB_ROOT/DEBIAN" "$DEB_ROOT/usr/bin" \
      "$DEB_ROOT/usr/share/applications" \
      "$DEB_ROOT/usr/share/icons/hicolor/512x512/apps" \
      "$DEB_ROOT/usr/share/lumen"
    install -m 755 "$BINARY" "$DEB_ROOT/usr/bin/lumen"
    install -m 644 "$ICON_SRC" "$DEB_ROOT/usr/share/icons/hicolor/512x512/apps/lumen.png"
    install -m 644 "$APPDIR/lumen.desktop" "$DEB_ROOT/usr/share/applications/lumen.desktop"
    printf '%s\n' "$VERSION" > "$DEB_ROOT/usr/share/lumen/version.txt"
    INSTALLED_KB="$(du -sk "$DEB_ROOT/usr" | cut -f1)"
    cat > "$DEB_ROOT/DEBIAN/control" <<CONTROL
Package: lumen
Version: $VERSION
Section: devel
Priority: optional
Architecture: $DEB_ARCH
Installed-Size: $INSTALLED_KB
Maintainer: Lumen contributors <noreply@lumen.invalid>
Depends: libc6, libgcc-s1, libx11-6, libxkbcommon0, libwayland-client0, libxcb1, libasound2t64 | libasound2, libssl3t64 | libssl3
Recommends: git, ca-certificates
Homepage: https://github.com/Neo1228/Lumen
Description: Native GPU coding-agent workspace
 Lumen is an all-Rust desktop coding-agent IDE with editor tabs, terminals,
 source control, browser tools, and multi-provider agent sessions.
CONTROL
    cat > "$DEB_ROOT/DEBIAN/postinst" <<'POSTINST'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database /usr/share/applications >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
POSTINST
    cat > "$DEB_ROOT/DEBIAN/postrm" <<'POSTRM'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database /usr/share/applications >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
POSTRM
    chmod 755 "$DEB_ROOT/DEBIAN/postinst" "$DEB_ROOT/DEBIAN/postrm"
    dpkg-deb --root-owner-group --build "$DEB_ROOT" "$DEB_OUT" >/dev/null
    rm -rf "$DEB_ROOT"
  else
    echo "package_linux: dpkg-deb not found; skipped .deb (set SKIP_DEB=1 to silence)"
  fi
fi

BUILT="$APPDIR, $TARBALL and $DESKTOP_OUT"
if [ -n "$DEB_OUT" ]; then
  BUILT="$BUILT, $DEB_OUT"
fi

if [ "${SKIP_APPIMAGE:-0}" = 1 ]; then
  echo "built $BUILT"
  exit 0
fi

TOOL="${APPIMAGE_TOOL:-}"
if [ -z "$TOOL" ] && command -v appimagetool >/dev/null 2>&1; then
  TOOL="$(command -v appimagetool)"
fi
if [ -z "$TOOL" ]; then
  echo "built $BUILT (appimagetool not found; install it and rerun, or set APPIMAGE_TOOL)"
  exit 0
fi
if [ ! -x "$TOOL" ]; then
  echo "package_linux: APPIMAGE_TOOL is not executable: $TOOL" >&2
  exit 1
fi
OUT="$BUNDLE_DIR/Lumen-$ARCH-$VERSION.AppImage"
rm -f "$OUT"
TOOL_ARGS=()
if [ "${APPIMAGE_EXTRACT_AND_RUN:-0}" = 1 ] || [[ "$TOOL" == *.AppImage ]]; then
  TOOL_ARGS+=(--appimage-extract-and-run)
fi
ARCH="$ARCH" "$TOOL" ${TOOL_ARGS[@]+"${TOOL_ARGS[@]}"} --no-appstream "$APPDIR" "$OUT"
echo "built $BUILT and $OUT"
