#!/usr/bin/env bash
# Runs `cargo test --doc` for the packages that have a doctest, and nothing when none has one.
# `cargo test --doc --workspace` compiles every library to find that out.
#
# Usage: scripts/ci/doctests.sh [--list] [cargo test flags...]
#
# A package is picked when a doc comment holds code rustdoc would run: a fence with no
# language or a Rust one, an indented block, a `/** */` fence, or a doc attribute that
# includes a file. A wrong pick only costs time, so doubtful cases are picked.
set -euo pipefail
cd "$(dirname "$0")/../.."

LIST=0
if [ "${1:-}" = "--list" ]; then
  LIST=1
  shift
fi

# Prints the file name once when it holds a doctest.
scan() {
  awk '
    function hit() { if (!(FILENAME in seen)) { seen[FILENAME] = 1; print FILENAME } }
    FNR == 1 { doc = 0; fence = 0; block = 0; blank = 0; list = 0 }
    /^[ \t]*#!?\[(cfg_attr\(.*)?doc[ \t]*=[ \t]*include_str/ { hit() }
    /^[ \t]*\/\*[*!]/ { block = 1 }
    block { if (/```/) hit(); if (/\*\//) block = 0; next }
    !/^[ \t]*\/\/(\/|!)/ { doc = 0; fence = 0; next }
    {
      text = $0
      sub(/^[ \t]*\/\/(\/|!)/, "", text)
      if (!doc) { doc = 1; blank = 1; list = 0 }
      if (text ~ /^[ \t]*(```|~~~)/) {
        if (fence) { fence = 0; next }
        fence = 1
        info = text
        sub(/^[ \t]*(```+|~~~+)[ \t]*/, "", info)
        count = split(info, word, /[, \t]+/)
        runs = 1
        for (i = 1; i <= count; i++) {
          if (word[i] == "ignore") { runs = 0; break }
          if (word[i] != "" && word[i] !~ /^(rust|no_run|should_panic|compile_fail|edition[0-9]+|E[0-9]+|test_harness)$/) runs = 0
        }
        if (runs) hit()
        next
      }
      if (fence) next
      if (text ~ /^[ \t]*$/) { blank = 1; next }
      if (text ~ /^ ?([-*+]|[0-9]+\.) /) list = 1
      else if (blank && text !~ /^  /) list = 0
      if (blank && !list && text ~ /^     /) hit()
      blank = 0
    }
  ' "$@"
}

packages=()
for manifest in crates/*/Cargo.toml apps/*/Cargo.toml; do
  dir=${manifest%/Cargo.toml}
  # Only library targets have doctests.
  [ -f "$dir/src/lib.rs" ] || continue
  files=()
  while IFS= read -r file; do files+=("$file"); done < <(find "$dir/src" -name '*.rs')
  # An assignment, so that a failing scan stops the script instead of reading as "none".
  found=$(scan "${files[@]}")
  [ -n "$found" ] || continue
  packages+=("$(sed -n 's/^name *= *"\(.*\)"/\1/p' "$manifest" | head -n 1)")
done

if [ "$LIST" = 1 ]; then
  [ ${#packages[@]} -eq 0 ] || printf '%s\n' "${packages[@]}"
  exit 0
fi
if [ ${#packages[@]} -eq 0 ]; then
  echo "doctests: no package has one"
  exit 0
fi
flags=()
for package in "${packages[@]}"; do flags+=(-p "$package"); done
exec cargo test "$@" "${flags[@]}" --doc
