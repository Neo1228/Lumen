#!/usr/bin/env bash
# Did the pull request that this push merged already pass with exactly this tree?
# Writes proven=true for ci.yml when it did, and nothing otherwise.
#
# The `proof` job of ci.yml names the tree it passed in an artifact. Only the run of the merged
# pull request's own head counts: that is the run the merge itself trusted. A run of another
# pull request, of a fork or of another workflow says nothing, however the artifact is named.
#
# Usage: GH_TOKEN=... GITHUB_REPOSITORY=owner/name GITHUB_SHA=commit scripts/ci/tree_proof.sh
set -euo pipefail

repo="${GITHUB_REPOSITORY:?}"
name="passed-tree-$(git rev-parse "${GITHUB_SHA:?}^{tree}")"

head="$(gh api "repos/$repo/commits/$GITHUB_SHA/pulls" --jq \
    '[.[] | select(.merged_at != null and .merge_commit_sha == env.GITHUB_SHA)][0].head.sha // empty')"
if [ -z "$head" ]; then
    echo "not proven: no merged pull request behind $GITHUB_SHA"
    exit 0
fi

runs="$(HEAD_SHA="$head" gh api "repos/$repo/actions/artifacts?name=$name" --jq \
    '.artifacts[] | select((.expired | not) and .workflow_run.head_sha == env.HEAD_SHA
        and .workflow_run.head_repository_id == .workflow_run.repository_id) | .workflow_run.id')"
for run in $runs; do
    kind="$(gh api "repos/$repo/actions/runs/$run" --jq '.event + " " + .path')"
    case "$kind" in
    "pull_request .github/workflows/ci.yml" | "pull_request .github/workflows/ci.yml@"*)
        echo "proven by run $run: $name"
        echo "proven=true" >>"${GITHUB_OUTPUT:-/dev/stdout}"
        exit 0
        ;;
    esac
done
echo "not proven: no run of $head passed $name"
