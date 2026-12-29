#!/usr/bin/env bash
# Verify assets/brand-marks against its SOURCES.tsv: every SVG has an allowed or non-official row
# with a matching sha256, and every such row has its file, URL, licence, date and reason. Offline.
# Usage: scripts/verify_brand_marks.sh
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIR="$ROOT/assets/brand-marks"
TSV="$DIR/SOURCES.tsv"
[ -s "$TSV" ] || { echo "MISSING $TSV"; exit 1; }
bad=0
for f in "$DIR"/*.svg; do
  [ -e "$f" ] || continue
  name="$(basename "$f")"
  want="$(awk -F '\t' -v f="$name" 'NR > 1 && $2 == f && ($7 == "allowed" || $7 == "official" || $7 == "non-official") { print $6 }' "$TSV" | sort -u)"
  have="$(shasum -a 256 <"$f" | cut -d' ' -f1)"
  if [ -z "$want" ]; then
    echo "NO usable row: $name"; bad=1
  elif [ "$want" != "$have" ]; then
    echo "DIFF: $name"; bad=1
  fi
done
while IFS=$'\t' read -r file want; do
  [ -f "$DIR/$file" ] && [ "$(shasum -a 256 <"$DIR/$file" | cut -d' ' -f1)" != "$want" ] && { echo "DIFF: $file"; bad=1; }
done < <(awk -F '\t' '$2 ~ /^\.\.\// { print $2 "\t" $6 }' "$TSV")
awk -F '\t' -v dir="$DIR" '
  NR == 1 { next }
  $7 != "allowed" && $7 != "official" && $7 != "non-official" && $7 != "denied" && $7 != "gap" { print "BAD decision for " $1 ": " $7; bad = 1 }
  $7 == "denied" || $7 == "gap" { next }
  $3 == "" || $5 == "" || $8 == "" || $9 == "" || $10 == "" { print "INCOMPLETE row: " $2; bad = 1 }
  system("test -f \"" dir "/" $2 "\"") != 0 { print "MISSING file for " $1 ": " $2; bad = 1 }
  END { exit bad }
' "$TSV" || bad=1
# Quality: clean vectors only, in every file a row names.
while IFS= read -r file; do
  f="$DIR/$file"
  [ -f "$f" ] || continue
  if grep -qE '<image|data:image|<!DOCTYPE|<style|<use|<mask|<text' "$f"; then
    echo "QUALITY raster, style, use, mask or text: $file"; bad=1
  fi
  grep -q 'viewBox="' "$f" || { echo "QUALITY no viewBox: $file"; bad=1; }
  if grep -qE '(^|[[:space:]])d=("[[:space:]]*"|"[^"]*(NaN|Infinity))' "$f"; then
    echo "QUALITY empty or non-finite path: $file"; bad=1
  fi
done < <(awk -F '\t' 'NR > 1 && $2 != "-" { print $2 }' "$TSV")
[ $bad -eq 0 ] && echo "all brand marks match SOURCES.tsv"
exit $bad
