#!/usr/bin/env bash
# Reclaim disk taken by local builds and test runs (scripts/ci/local_disk.py). Lists by default.
#
#   scripts/clean_artifacts.sh                 show what would be removed and its size
#   scripts/clean_artifacts.sh --apply         remove incremental caches and day-old scratch files
#   scripts/clean_artifacts.sh --apply --all   remove the whole build folders
#
# Covers this checkout, the other worktrees and .local/targets. A folder that a process uses or a
# build holds is kept, and so is another checkout's folder built in within a day. The offline
# registry and toolchain under .local are never touched.
exec python3 -B "$(dirname "$0")/ci/local_disk.py" clean "$@"
