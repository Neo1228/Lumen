#!/usr/bin/env bash
# Reclaim disk taken by build and test artifacts inside this checkout. Lists by default.
#   scripts/clean_artifacts.sh            show what would be removed and its size
#   scripts/clean_artifacts.sh --apply    remove incremental caches and day-old scratch files
#   scripts/clean_artifacts.sh --apply --all   also remove the whole target directory
# The offline registry and toolchain under .local are never touched.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

APPLY=0
ALL=0
for arg in "$@"; do
  case "$arg" in
    --apply) APPLY=1 ;;
    --all) ALL=1 ;;
    *) echo "clean_artifacts: unknown flag: $arg" >&2; exit 2 ;;
  esac
done

if [ "$APPLY" = 1 ] && { pgrep -x cargo >/dev/null 2>&1 || pgrep -x rustc >/dev/null 2>&1; }; then
  echo "clean_artifacts: a build is running; try again when it has finished" >&2
  exit 1
fi

paths=()
if [ "$ALL" = 1 ]; then
  [ -d target ] && paths+=(target)
else
  for dir in target/*/incremental target/*/*/incremental; do
    [ -d "$dir" ] && paths+=("$dir")
  done
fi
if [ -d .local/tmp ]; then
  while IFS= read -r entry; do
    paths+=("$entry")
  done < <(find .local/tmp -mindepth 1 -maxdepth 1 -mtime +0)
fi

if [ "${#paths[@]}" = 0 ]; then
  echo "clean_artifacts: nothing to remove"
  exit 0
fi
du -shc "${paths[@]}" | tail -n 1
printf '  %s\n' "${paths[@]}" | head -n 20
if [ "$APPLY" = 1 ]; then
  rm -rf -- "${paths[@]}"
  echo "clean_artifacts: removed ${#paths[@]} path(s)"
else
  echo "clean_artifacts: dry run; pass --apply to remove"
fi
