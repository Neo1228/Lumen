#!/usr/bin/env bash
# Classify the pull request / push diff for CI path filtering.
#
# Writes `code=true` when any changed file is not documentation, `code=false` for
# documentation-only changes. Workflow-level `paths` filters are deliberately not used:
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

changed="$(git diff --name-only "$base" "$head" 2>/dev/null || true)"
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
    *) code=true; break ;;
  esac
done <<<"$changed"

echo "changed files:"
printf '%s\n' "$changed" | sed 's/^/  /'
echo "code=$code"
echo "code=$code" >>"${GITHUB_OUTPUT:-/dev/stdout}"
