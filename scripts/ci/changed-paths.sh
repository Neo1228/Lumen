#!/usr/bin/env bash
# Classify the pull request / push diff for CI path filtering.
#
# Writes `code=false` when every changed file is documentation or a workflow that
# ci.yml does not run, else `code=true`. Workflow-level `paths` filters are not used:
# a skipped workflow leaves required status checks pending and blocks the merge.
set -euo pipefail

event="${EVENT_NAME:-}"
base="${BASE_SHA:-}"
head="${HEAD_SHA:-}"

if [ "$event" = "workflow_dispatch" ]; then
  echo "manual dispatch: run all jobs"
  echo "code=true" >>"${GITHUB_OUTPUT:-/dev/stdout}"
  exit 0
fi

if [ -z "$base" ] || [ -z "$head" ] || [[ "$base" =~ ^0+$ ]]; then
  echo "no base revision: run all jobs"
  echo "code=true" >>"${GITHUB_OUTPUT:-/dev/stdout}"
  exit 0
fi

# A pull request is judged by its own changes (merge base to head), not by what the
# base branch gained since it forked. --no-renames lists both names of a moved file,
# so code moved into docs/ still counts.
range=("$base" "$head")
[ "$event" = "pull_request" ] && range=("$base...$head")
changed="$(git diff --name-only --no-renames "${range[@]}" 2>/dev/null || true)"
if [ -z "$changed" ]; then
  echo "empty diff: run all jobs"
  echo "code=true" >>"${GITHUB_OUTPUT:-/dev/stdout}"
  exit 0
fi

code=false
while IFS= read -r path; do
  [ -n "$path" ] || continue
  case "$path" in
    # Rust tests read these documents, so a change to them runs the tests.
    docs/reference/telemetry.md|docs/schemas/*) code=true; break ;;
    docs/*|website/*|*.md|LICENSE*|.github/ISSUE_TEMPLATE/*) ;;
    # Other workflows: no job of ci.yml reads or runs them.
    .github/workflows/pages.yml|.github/workflows/release.yml|.github/workflows/extended.yml|.github/workflows/cache-cleanup.yml) ;;
    *) code=true; break ;;
  esac
done <<<"$changed"

echo "changed files:"
printf '%s\n' "$changed" | sed 's/^/  /'
echo "code=$code"
echo "code=$code" >>"${GITHUB_OUTPUT:-/dev/stdout}"
