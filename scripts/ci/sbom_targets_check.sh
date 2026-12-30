#!/usr/bin/env bash
# The macOS app is universal but its SBOM lists one graph, x86_64. That is complete only while
# the arm64 build has no crate that x86_64 lacks.
#   scripts/ci/sbom_targets_check.sh [extra cargo args, such as --offline]
set -euo pipefail
cd "$(dirname "$0")/../.."

crates() {
  # CI asks for colours, which would hide the `(*)` of a crate listed before.
  cargo --color never tree --locked -p lumen --target "$1" -e normal,build --prefix none --format '{p}' "${@:2}" |
    sed 's/ (\*)$//' | LC_ALL=C sort -u
}
arm="$(crates aarch64-apple-darwin "$@")"
intel="$(crates x86_64-apple-darwin "$@")"
only="$(LC_ALL=C comm -23 <(printf '%s\n' "$arm") <(printf '%s\n' "$intel"))"
if [ -n "$only" ]; then
  printf 'sbom_targets_check: FAIL: only the arm64 build has:\n%s\n' "$only" >&2
  echo "Make the macOS SBOM cover both graphs (.github/workflows/release.yml)." >&2
  exit 1
fi
echo "sbom_targets_check: ok"
