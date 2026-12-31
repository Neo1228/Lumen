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

emit() {
  echo "code=$1"
  echo "code=$1" >>"${GITHUB_OUTPUT:-/dev/null}"
  exit 0
}

if [ "$event" = "workflow_dispatch" ]; then
  echo "manual dispatch: run all jobs"
  emit true
fi
if [ -z "$base" ] || [ -z "$head" ] || [[ "$base" =~ ^0+$ ]]; then
  echo "no base revision: run all jobs"
  emit true
fi

# A pull request is judged by its own changes (merge base to head), not by what the
# base branch gained since it forked. --no-renames lists both names of a moved file,
# so code moved into docs/ still counts.
range=("$base" "$head")
[ "$event" = "pull_request" ] && range=("$base...$head")
changed="$(git diff --name-only --no-renames "${range[@]}" 2>/dev/null || true)"
if [ -z "$changed" ]; then
  echo "empty diff: run all jobs"
  emit true
fi

code=false
while IFS= read -r path; do
  [ -n "$path" ] || continue
  case "$path" in
    # Rust tests read these documents, so a change to them runs the tests (DOCUMENTS in
    # test_plan.py).
    docs/reference/telemetry.md|docs/schemas/*|docs/development/i18n-coverage.md) code=true; break ;;
    # Built into the app, Markdown included.
    crates/*/assets/*) code=true; break ;;
    docs/*|website/*|*.md|LICENSE*|.github/ISSUE_TEMPLATE/*) ;;
    # Other workflows: no job of ci.yml reads or runs them.
    .github/workflows/pages.yml|.github/workflows/release.yml|.github/workflows/extended.yml|.github/workflows/cache-cleanup.yml|.github/workflows/ci-health.yml|.github/workflows/red-main.yml) ;;
    *) code=true; break ;;
  esac
done <<<"$changed"

echo "changed files:"
printf '%s\n' "$changed" | sed 's/^/  /'
emit "$code"
