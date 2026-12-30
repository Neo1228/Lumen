#!/usr/bin/env bash
# Keep the build folder from filling the disk between long local runs: drop incremental caches and
# every build hash folder but the newest two per package under target/debug/build. Cargo rebuilds
# anything it still needs, so this only costs time. Also removes per-run test temp roots
# (`lumen-run.*`) older than an hour, left behind when a run was killed.
#
#   scripts/ci/prune_build.sh [TARGET_DIR]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
target="${1:-${CARGO_TARGET_DIR:-$ROOT/target}}"
debug="$target/debug"

before=$(df -k "$ROOT" | awk 'NR==2 {print $4}')
rm -rf "$debug/incremental"
if [ -d "$debug/build" ]; then
  for package in "$debug/build"/*/; do
    [ -d "$package" ] || continue
    # Newest first; everything after the second entry goes.
    find "$package" -mindepth 1 -maxdepth 1 -type d -print0 |
      xargs -0 ls -dt 2>/dev/null | tail -n +3 | while IFS= read -r stale; do
        rm -rf "$stale"
      done
  done
fi
find "${TMPDIR:-/tmp}" /tmp -maxdepth 1 -type d -name 'lumen-run.*' -mmin +60 \
  -exec rm -rf {} + 2>/dev/null || true
after=$(df -k "$ROOT" | awk 'NR==2 {print $4}')
echo "prune_build: free $((before / 1048576)) GiB -> $((after / 1048576)) GiB"
