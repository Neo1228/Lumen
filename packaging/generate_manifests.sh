#!/usr/bin/env bash
# Write the Homebrew cask and the winget manifests of one release from its checksum file. The
# release workflow attaches the output to the GitHub release; submitting it to a tap or to
# microsoft/winget-pkgs stays a manual step (docs/development/packaging.md).
#
# Usage: packaging/generate_manifests.sh <artifact-dir> <version> [out-dir]
# <artifact-dir> holds SHA256SUMS (scripts/release_checksums.sh); out-dir defaults to it.
# Env: RELEASE_DATE=YYYY-MM-DD (default: today, UTC)
#
# A pre-release version (with a `-` suffix) writes nothing: both repositories track stable
# releases.
set -euo pipefail

DIR="${1:?usage: generate_manifests.sh <artifact-dir> <version> [out-dir]}"
VERSION="${2:?usage: generate_manifests.sh <artifact-dir> <version> [out-dir]}"
OUT="${3:-$DIR}"

case "$VERSION" in
*-*)
  echo "generate_manifests: $VERSION is a pre-release; nothing to write"
  exit 0
  ;;
esac
if [[ ! "$VERSION" =~ ^[0-9]+(\.[0-9]+){1,3}$ ]]; then
  echo "generate_manifests: invalid version '$VERSION'" >&2
  exit 2
fi

SUMS="$DIR/SHA256SUMS"
if [ ! -f "$SUMS" ]; then
  echo "generate_manifests: missing $SUMS" >&2
  exit 1
fi

# The digest of one file name listed in SHA256SUMS.
digest() {
  local value
  value="$(awk -v name="$1" '{ file = $2; sub(/^\*/, "", file) } file == name { print $1; exit }' "$SUMS")"
  if [[ ! "$value" =~ ^[0-9a-fA-F]{64}$ ]]; then
    echo "generate_manifests: no SHA-256 for $1 in $SUMS" >&2
    return 1
  fi
  printf '%s\n' "$value"
}

DMG="Lumen-$VERSION-macos-universal.dmg"
ZIP="Lumen-$VERSION-windows-x86_64.zip"
DMG_SHA="$(digest "$DMG" | tr 'A-F' 'a-f')"
ZIP_SHA="$(digest "$ZIP" | tr 'a-f' 'A-F')"

REPO="https://github.com/Neo1228/Lumen"
DOWNLOAD="$REPO/releases/download/v$VERSION"
RELEASE_DATE="${RELEASE_DATE:-$(date -u +%Y-%m-%d)}"
SHORT="Coding-agent workspace with editor, terminal and Git tools"

mkdir -p "$OUT"

# The token carries the owner name because homebrew/cask already has an unrelated `lumen` cask
# that also installs a `Lumen.app` (token rules in the Cask Cookbook).
CASK="$OUT/neo1228-lumen.rb"
cat >"$CASK" <<CASK
cask "neo1228-lumen" do
  version "$VERSION"
  sha256 "$DMG_SHA"

  url "$REPO/releases/download/v#{version}/Lumen-#{version}-macos-universal.dmg"
  name "Lumen"
  desc "$SHORT"
  homepage "$REPO"

  livecheck do
    url :url
    strategy :github_latest
  end

  auto_updates true
  conflicts_with cask: "lumen"
  depends_on macos: :ventura

  app "Lumen.app"
  binary "#{appdir}/Lumen.app/Contents/Resources/bin/lumen"

  zap trash: [
    "~/.lumen",
    "~/Library/Caches/lumen",
    "~/Library/Preferences/com.lumen.lumen.plist",
    "~/Library/Saved Application State/com.lumen.lumen.savedState",
  ]
end
CASK

ID="Neo1228.Lumen"
SCHEMA="1.12.0"
header() {
  # The `$schema` key is literal YAML, not a shell variable.
  # shellcheck disable=SC2016
  printf '# yaml-language-server: $schema=https://aka.ms/winget-manifest.%s.%s.schema.json\n\n' "$1" "$SCHEMA"
}

{
  header version
  cat <<YAML
PackageIdentifier: $ID
PackageVersion: $VERSION
DefaultLocale: en-US
ManifestType: version
ManifestVersion: $SCHEMA
YAML
} >"$OUT/$ID.yaml"

{
  header installer
  cat <<YAML
PackageIdentifier: $ID
PackageVersion: $VERSION
Platform:
- Windows.Desktop
InstallerType: zip
NestedInstallerType: portable
NestedInstallerFiles:
- RelativeFilePath: lumen.exe
  PortableCommandAlias: lumen
# lumen.exe links the Visual C++ runtime dynamically.
Dependencies:
  PackageDependencies:
  - PackageIdentifier: Microsoft.VCRedist.2015+.x64
# Lumen has its own signed updater.
RequireExplicitUpgrade: true
ReleaseDate: $RELEASE_DATE
Installers:
- Architecture: x64
  InstallerUrl: $DOWNLOAD/$ZIP
  InstallerSha256: $ZIP_SHA
ManifestType: installer
ManifestVersion: $SCHEMA
YAML
} >"$OUT/$ID.installer.yaml"

{
  header defaultLocale
  cat <<YAML
PackageIdentifier: $ID
PackageVersion: $VERSION
PackageLocale: en-US
Publisher: Neo1228
PublisherUrl: https://github.com/Neo1228
PublisherSupportUrl: $REPO/issues
PackageName: Lumen
PackageUrl: $REPO
License: MIT OR Apache-2.0
LicenseUrl: $REPO/blob/v$VERSION/LICENSE-MIT
ShortDescription: $SHORT
Moniker: lumen-ide
Tags:
- agent
- editor
- git
- ide
- terminal
ReleaseNotesUrl: $REPO/releases/tag/v$VERSION
ManifestType: defaultLocale
ManifestVersion: $SCHEMA
YAML
} >"$OUT/$ID.locale.en-US.yaml"

echo "wrote $CASK and the $ID winget manifests in $OUT"
