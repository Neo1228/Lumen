#!/usr/bin/env bash
# Licence notice gate: every file under assets/ has a known licence, each notice is complete,
# and every packaging script ships the notices.
#
# Usage: scripts/check_licenses.sh
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

errors=0
fail() {
  echo "  $*" >&2
  errors=$((errors + 1))
}

# A notice must be present and carry a copyright line and the licence's closing terms.
need_notice() {
  local asset="$1" notice="$2" marker
  shift 2
  if [ ! -s "$notice" ]; then
    fail "$asset: missing notice $notice"
    return
  fi
  for marker in "Copyright" "$@"; do
    grep -qF "$marker" "$notice" || fail "$asset: $notice lacks \"$marker\""
  done
}

need_ofl() {
  need_notice "$1" "$2" "SIL OPEN FONT LICENSE" "PERMISSION & CONDITIONS" "TERMINATION" \
    "OTHER DEALINGS IN THE FONT SOFTWARE"
}

while IFS= read -r asset; do
  [ -f "$asset" ] || continue
  case "$asset" in
    assets/fonts/*.txt | assets/*/LICENSE | assets/*/README.md) ;;
    assets/fonts/Geist-*) need_ofl "$asset" assets/fonts/Geist-OFL.txt ;;
    assets/fonts/JetBrainsMono-*) need_ofl "$asset" assets/fonts/JetBrainsMono-OFL.txt ;;
    assets/fonts/NotoSans*) need_ofl "$asset" assets/fonts/NotoSansCJK-OFL.txt ;;
    assets/fonts/Pretendard*) need_ofl "$asset" assets/fonts/Pretendard-LICENSE.txt ;;
    assets/icons/*.svg) need_notice "$asset" assets/icons/LICENSE "ISC License" "The MIT License" ;;
    assets/brand-icons/*.svg) need_notice "$asset" assets/brand-icons/LICENSE "MIT License" ;;
    # Integration marks: each licence recorded in assets/brand-marks/SOURCES.tsv.
    assets/brand-marks/LICENSE-* | assets/brand-marks/SOURCES.tsv) ;;
    assets/brand-marks/github-*.svg | assets/brand-marks/linear-*.svg)
      grep -qF "trademarks of their owners" assets/brand-marks/README.md ||
        fail "$asset: assets/brand-marks/README.md lacks the trademark notice"
      ;;
    assets/brand-marks/gitlab.svg | assets/brand-marks/bitbucket.svg | assets/brand-marks/jira.svg)
      need_notice "$asset" assets/brand-marks/LICENSE-simple-icons "CC0 1.0 Universal" ;;
    assets/brand-marks/gitea.svg)
      need_notice "$asset" assets/brand-marks/LICENSE-gitea "Permission is hereby granted" "THE SOFTWARE IS PROVIDED" ;;
    assets/brand-marks/azure-devops.svg)
      need_notice "$asset" assets/brand-marks/LICENSE-devicon "MIT License" "THE SOFTWARE IS PROVIDED" ;;
    # Lumen's own artwork, under the project licences.
    assets/blobs/* | assets/lumen*) ;;
    *) fail "$asset: no licence rule; add its notice and a rule in scripts/check_licenses.sh" ;;
  esac
done < <(git ls-files --cached --others --exclude-standard -- assets)

stage="$(mktemp -d "${TMPDIR:-/tmp}/lumen-notices.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
scripts/install_notices.sh "$stage"
for notice in assets/fonts/*.txt; do
  [ -s "$stage/fonts/${notice##*/}" ] || fail "install_notices.sh does not ship $notice"
done
for notice in LICENSE-APACHE LICENSE-MIT icons/LICENSE brand-icons/LICENSE brand-marks/LICENSE-devicon brand-marks/LICENSE-gitea; do
  [ -s "$stage/$notice" ] || fail "install_notices.sh does not ship $notice"
done
for script in scripts/package_*.sh; do
  grep -q 'install_notices\.sh' "$script" || fail "$script does not call scripts/install_notices.sh"
done

if [ "$errors" -gt 0 ]; then
  echo "check_licenses: $errors failure(s)" >&2
  exit 1
fi
echo "check_licenses: ok"
