#!/usr/bin/env bash
# Delete GitHub Actions caches that no run can use again, so the 10 GB repository
# limit holds the entries that runs restore.
#
# Deletes:
#   - caches of pull requests that are no longer open;
#   - caches of branches that no longer exist, and of tags;
# - on the default branch, all but the newest entry of each key prefix (the key
#   without its trailing hashes and the run number behind them), that is, entries
#   for an old lock file or toolchain, and those a newer run replaced.
# The system packages (apt*) have one entry for each package list and runner image version, all of
# them in use: two images run side by side while a new one is rolled out.
# A cache of a removed job, or of an old image, stays until GitHub evicts it (7 days without a read).
#
# Usage: GH_TOKEN=... GITHUB_REPOSITORY=owner/name scripts/ci/cache_sweep.sh
# DRY_RUN=1 lists the entries without deleting them.
set -euo pipefail

repo="${GITHUB_REPOSITORY:?set GITHUB_REPOSITORY to owner/name}"

default_branch="$(gh api "repos/$repo" --jq .default_branch)"
open_prs="$(gh api --paginate "repos/$repo/pulls?state=open&per_page=100" --jq '.[].number')"
branches="$(gh api --paginate "repos/$repo/branches?per_page=100" --jq '.[].name')"
# Newest first: the first entry of a prefix is the one to keep.
caches="$(gh api --paginate "repos/$repo/actions/caches?per_page=100&sort=created_at&direction=desc" \
  --jq '.actions_caches[] | [.id, .ref, .key, .size_in_bytes] | @tsv')"

kept=$'\n'
count=0
bytes=0
while IFS=$'\t' read -r id ref key size; do
  [ -n "$id" ] || continue
  reason=""
  case "$ref" in
    refs/pull/*)
      number="${ref#refs/pull/}"
      number="${number%%/*}"
      grep -qxF -- "$number" <<<"$open_prs" || reason="pull request #$number is not open"
      ;;
    "refs/heads/$default_branch")
      prefix="$(sed -E 's/(-[0-9a-f]{8,})+(-[0-9]+)?$//' <<<"$key")"
      case "$key" in apt*) prefix="$key" ;; esac
      case "$kept" in
        *$'\n'"$prefix"$'\n'*) reason="superseded on $default_branch" ;;
        *) kept+="$prefix"$'\n' ;;
      esac
      ;;
    refs/heads/*)
      grep -qxF -- "${ref#refs/heads/}" <<<"$branches" || reason="branch is gone"
      ;;
    refs/tags/*) reason="tag cache" ;;
  esac
  [ -n "$reason" ] || continue
  echo "delete $key ($ref, $((size / 1048576)) MB): $reason"
  count=$((count + 1))
  bytes=$((bytes + size))
  if [ -z "${DRY_RUN:-}" ]; then
    # Another sweep or GitHub's own eviction may have removed it already.
    gh api -X DELETE "repos/$repo/actions/caches/$id" >/dev/null || echo "  already gone: $id"
  fi
done <<<"$caches"

echo "${DRY_RUN:+dry run: }$count caches, $((bytes / 1048576)) MB"
