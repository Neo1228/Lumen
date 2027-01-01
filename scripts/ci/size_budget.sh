#!/usr/bin/env bash
# Binary size alarm for the release app. It runs in the nightly extended.yml job, so it is not a
# gate: it blocks no pull request. The budget is for macOS arm64 only (the platform
# extended.yml builds in release); a size on another platform says nothing against it.
#
#   cargo build --locked --release -p lumen && scripts/ci/size_budget.sh target/release/lumen
#
# Raising it is deliberate: measure, set BASE_BYTES to the new size, say in the commit message
# what grew, and update docs/development/benchmarks.md.
set -euo pipefail

# Measured 2027-01-01 (commit f75bf16a) with the release profile of Cargo.toml. It was 90530672 on
# 2026-12-30. SVG files and PDF pages drawn without outside programs are about 7.5 MB of the growth;
# docs/development/benchmarks.md lists where they are.
BASE_BYTES=105003520
BUDGET_BYTES=$((BASE_BYTES + BASE_BYTES / 10))

bin="${1:?usage: size_budget.sh <release binary>}"
if [ "$(uname -s)-$(uname -m)" != "Darwin-arm64" ]; then
  # In CI a skip would turn the gate off unnoticed, such as after a runner change.
  if [ -n "${CI:-}" ]; then
    echo "size_budget: FAIL the budget is for macOS arm64, this CI runner is $(uname -s)-$(uname -m)" >&2
    exit 1
  fi
  echo "size_budget: skipped, the budget is for macOS arm64 (this is $(uname -s)-$(uname -m))"
  exit 0
fi
size="$(wc -c <"$bin" | tr -d ' ')"
if [ "$size" -gt "$BUDGET_BYTES" ]; then
  echo "size_budget: FAIL $bin is $size bytes, over the macOS arm64 budget of $BUDGET_BYTES bytes" >&2
  echo "  (baseline $BASE_BYTES + 10%). If the growth is wanted, set BASE_BYTES=$size in" >&2
  echo "  scripts/ci/size_budget.sh and record why in the commit and docs/development/benchmarks.md." >&2
  exit 1
fi
echo "size_budget: ok $size bytes (budget $BUDGET_BYTES, baseline $BASE_BYTES)"
